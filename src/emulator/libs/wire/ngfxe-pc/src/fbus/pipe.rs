// SPDX-License-Identifier: MPL-2.0

//! OBEX over the FBUS cable: a Phonet pipe between the PC and the phone's OBEX server, set up by the phone's pipe
//! controller. \[C:fw, C:run: the 3220 with 06.22 and the 6020 with 05.22\]
//!
//! | The PC | The phone |
//! |---|---|
//! | `WHO_SERVES` | the server's object |
//! | `CREATE`, from the PC to that object | the controller asks the PC to join: `CONNECT` |
//! | joined | the pipe is there: `CREATED` |
//! | the largest packet it takes (`SIZE`) | the server says stop, and the controller asks to open: `ENABLE` |
//! | opened | the server says go: from here on, data |
//!
//! The PC never opens the pipe itself: the server asks for that once it has the PC's size, and one that is open by then
//! stays silent.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_phonet::fbus::DEV_PC;

use super::link::{Link, Message};
use crate::error::{Error, timed_out};
use crate::io::{Io, secs};
use crate::obex::ObexStream;
use crate::obex::client::{ANSWER, Carrier, Client};
use crate::sync::{self, Synced, version};

/// The OBEX server's resource.
const PN_OBEX: u8 = 0x36;
/// `COMMON_MESSAGE` that asks a service for its version: the answer has the server's object as its sender.
const WHO_SERVES: [u8; 7] = [0x00, 0x01, 0x01, COMMON_MESSAGE, 0x12, 0x00, 0x00];
/// See [`WHO_SERVES`]; the answer has the same id.
const COMMON_MESSAGE: u8 = 0xF0;
/// The pipes' resource; its controller is the phone's object 0.
const PN_PIPE: u8 = 0xD9;
/// The messages' ids: a pipe made, taken away and used.
const CREATE: u8 = 0x00;
/// See [`CREATE`].
const REMOVE: u8 = 0x02;
/// The answer's message id to [`REMOVE`].
const REMOVED: u8 = 0x03;
/// Octets of the pipe's other end.
const DATA: u8 = 0x20;
/// The controller asks an end to join, and the end's answer.
const CONNECT: u8 = 0x40;
/// See [`CONNECT`].
const CONNECTED: u8 = 0x41;
/// The controller asks an end to open the pipe, and the end's answer.
const ENABLE: u8 = 0x46;
/// See [`ENABLE`].
const ENABLED: u8 = 0x47;
/// What an end says of itself.
const STATUS: u8 = 0x60;
/// The pipe is there.
const CREATED: u8 = 0x61;
/// The kind of end that both are: a plain way of octets.
const PLAIN: u8 = 0x05;
/// The octet behind [`PLAIN`] and three zeros in a [`STATUS`] that lets the other end send; 01 stops it.
const GO: u8 = 0x02;
/// What a pipe to the OBEX server is for, in the last block of [`CREATE`]: synchronisation. 0 leaves it open, and the
/// 3220 then doesn't answer the CONNECT; 2 is its inbox, 3 its folders \[C:fw: 06.22\].
const TO_SYNCHRONISE: u8 = 0x04;
/// The most octets in one message, either way.
const SIZE: u16 = 0x0200;
/// How long the phone may take for each step; its controller gives an end five seconds to join.
const PATIENCE: Duration = Duration::from_secs(8);

/// The pipe, open: OBEX over the cable.
#[derive(Debug)]
pub struct Pipe<'a> {
    link: &'a mut Link,
    /// Its number, the controller's.
    handle: u8,
    /// The server takes data now.
    go: bool,
    stream: ObexStream,
    packets: VecDeque<Vec<u8>>,
}

/// `m` is the pipes' message `id`.
fn is(m: &Message, id: u8) -> bool {
    m.typ == PN_PIPE && m.msgid() == Some(id)
}

impl<'a> Pipe<'a> {
    /// Opens a pipe to the phone's OBEX server, to synchronise.
    ///
    /// # Errors
    ///
    /// The phone has no such server on its cable, or it did not join.
    pub async fn open(link: &'a mut Link) -> Result<Pipe<'a>, Error> {
        let none = || Error::Protocol(String::from("the phone has no OBEX on its cable"));
        link.send(PN_OBEX, &WHO_SERVES);
        let serves = |m: &Message| m.typ == PN_OBEX && m.msgid() == Some(COMMON_MESSAGE);
        let who = link.wait(serves, PATIENCE).await.ok_or_else(none)?;
        let server = who.payload.get(1).copied().ok_or_else(none)?;

        // closed at first, of the usual priority; the PC's end and the server's; one more block, what it is for
        let mut create = alloc::vec![0x00, 0x01, 0x03, CREATE, 0x00, 0x00];
        create.extend([DEV_PC, 0x01, PLAIN, 0x00]);
        create.extend([0x00, server, PLAIN, 0x01]);
        create.extend([0x00, 0x04, TO_SYNCHRONISE, 0x00]);
        link.send(PN_PIPE, &create);
        let asked = link.wait(|m| is(m, CONNECT), PATIENCE).await.ok_or_else(none)?;
        let (Some(&turn), Some(&handle)) = (asked.payload.get(2), asked.payload.get(4)) else {
            return Err(none());
        };
        let mut pipe = Pipe {
            link,
            handle,
            go: false,
            stream: ObexStream::new(),
            packets: VecDeque::new(),
        };
        pipe.say(turn, CONNECTED, &[0x00; 5]);
        pipe.heard(CREATED).await.ok_or_else(none)?;
        let [h, l] = SIZE.to_be_bytes();
        pipe.say(0x00, STATUS, &[PLAIN, 0x01, 0x00, 0x00, h, l]);
        let asked = pipe.heard(ENABLE).await.ok_or_else(none)?;
        pipe.say(asked.payload[2], ENABLED, &[0x00; 3]);
        Ok(pipe)
    }

    /// Takes the pipe away. What went over it counts whether or not the phone says that it is gone, so its silence is
    /// a note alone.
    pub async fn close(mut self) {
        self.say(0x04, REMOVE, &[0x00]);
        if self.heard(REMOVED).await.is_none() {
            self.log("the phone did not close its OBEX on the cable");
        }
    }

    /// Sends the pipe's message `id` with `body` behind the handle; `turn` ties an answer to its question.
    fn say(&mut self, turn: u8, id: u8, body: &[u8]) {
        let mut m = alloc::vec![0x00, 0x01, turn, id, self.handle];
        m.extend_from_slice(body);
        self.link.send(PN_PIPE, &m);
    }

    /// The phone's next message `id`.
    async fn heard(&mut self, id: u8) -> Option<Message> {
        self.link.wait(|m| is(m, id), PATIENCE).await
    }

    /// Takes the next message about the data in at most `patience`: octets, or the server's stop and go. `false`: none.
    async fn next(&mut self, patience: Duration) -> bool {
        let handle = self.handle;
        let ours = move |m: &Message| (is(m, DATA) || is(m, STATUS)) && m.payload.get(4) == Some(&handle);
        let Some(m) = self.link.wait(ours, patience).await else {
            return false;
        };
        if m.msgid() == Some(DATA) {
            self.packets.extend(self.stream.feed(&m.payload[5..]));
        } else if let [_, _, _, _, _, PLAIN, 0x00, _, _, say, ..] = m.payload[..] {
            self.go = say == GO;
        }
        true
    }
}

impl Carrier for Pipe<'_> {
    fn io(&self) -> &Io {
        self.link.io()
    }

    fn log(&mut self, line: &str) {
        self.io().note(line);
    }

    async fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>, Error> {
        let silent = || timed_out("the phone did not answer");
        while !self.go {
            if !self.next(secs(ANSWER)).await {
                return Err(silent());
            }
        }
        for part in packet.chunks(usize::from(SIZE)) {
            self.say(0x00, DATA, part);
        }
        loop {
            if let Some(p) = self.packets.pop_front() {
                return Ok(p);
            }
            if !self.next(secs(ANSWER)).await {
                return Err(silent());
            }
        }
    }
}

/// Synchronises `stores` of `service` with the phone at the other end of `link`, looked for up to `timeout`, once it
/// has said that it has a hardware version.
///
/// # Errors
///
/// The phone is not there, or has no such service on its cable; [`sync::run`]'s.
pub async fn synchronise(
    link: &mut Link,
    service: Box<ngfxe_syncml::Service>,
    stores: &[String],
    names: &ngfxe_syncml::Names,
    timeout: Duration,
    obex_max: usize,
) -> Result<Synced, Error> {
    let has = version::ask(link, timeout).await;
    if !has.map_err(|e| Error::Timeout(e.to_string()))? {
        return Ok(Synced::NoVersion);
    }
    let mut pipe = Pipe::open(link).await?;
    let max = u16::try_from(obex_max).unwrap_or(u16::MAX);
    let done = match Client::connect(&mut pipe, Some(sync::TARGET), max).await {
        Ok(client) => sync::run(&mut pipe, client, service, (stores, names), obex_max).await,
        Err(e) => Err(e),
    };
    pipe.close().await;
    match done {
        // it has answered before: this phone left in the middle
        Err(Error::Timeout(_)) => Ok(Synced::Ended),
        done => done,
    }
}
