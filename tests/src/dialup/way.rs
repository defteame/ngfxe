// SPDX-License-Identifier: MPL-2.0

//! The lines a PC has to the phone's modem, over infrared and over the USB cable, with the [`call`] over each; and the
//! PC beside a phone that runs in the same process ([`Caller`]).

use std::time::Duration;

use ngfxe_emu_proto::common::LinkId;
use ngfxe_pc::io::{Line, Task};
use ngfxe_pc::usb::descriptor::MODEM;
use ngfxe_pc::usb::host::setup;
use ngfxe_pc::usb::pipe::Pair;
use ngfxe_pc::usb::session as usb;
use ngfxe_pc_tcp::engine::{Error, Framing, Io, OUR_CLIENT_LSAP, Options, Peer, Stream, session};

use super::call::{Call, call};

/// How long the PC looks for the phone, and how long it waits for the connection.
const LOOK: Duration = Duration::from_secs(60);
const CONNECT: Duration = Duration::from_secs(20);
/// `SET_LINE_CODING` to a modem \[C:doc: CDC 1.1, 6.2.12\], and what a dialler sets: 115,200 bits a second, one stop
/// bit, no parity, eight bits.
const LINE_CODING: [u8; 2] = [0x21, 0x20];
const CODING: [u8; 7] = [0x00, 0xC2, 0x01, 0x00, 0, 0, 8];
/// `SET_CONTROL_LINE_STATE` to a modem \[C:doc: CDC 1.1, 6.2.14\]: a program has it open (DTR and RTS), or none has.
const LINE_STATE: [u8; 2] = [0x21, 0x22];
const OPEN: u16 = 3;
const SHUT: u16 = 0;

/// The call over infrared, from `p`'s first look for a phone to the end of the connection.
///
/// # Errors
/// The phone isn't found, or doesn't open its line.
pub async fn over_infrared(mut p: Box<Peer>, io: Io) -> Result<Call, Error> {
    // each step boxed: the frame would hold every one of them otherwise
    let s = Box::pin(open(&mut p)).await?;
    let c = Box::pin(call_on(&mut p, io, s)).await?;
    Box::pin(p.disconnect()).await?;
    Ok(c)
}

/// The call over the USB cable, from the look for a phone on it to its modem's port closed again.
///
/// # Errors
/// No phone is there, or it has no modem on its USB, or doesn't open it.
pub async fn over_usb(io: Io) -> Result<Call, Error> {
    let (mut host, phone) = Box::pin(usb::connect(&io, LOOK)).await?;
    let modem = phone.configuration.functions(MODEM).next();
    let modem = modem.ok_or_else(|| Error::Protocol(String::from("the phone has no modem on its USB")))?;
    let port = u16::from(modem.control);
    let speed = setup(LINE_CODING, 0, port, CODING.len() as u16);
    Box::pin(host.request(&phone, speed, &CODING, "set its modem's speed")).await?;
    let state = |to| setup(LINE_STATE, to, port, 0);
    Box::pin(host.request(&phone, state(OPEN), &[], "open its modem")).await?;
    let mut line = Box::pin(Pair::open(host, &phone, &modem)).await?;
    let c = Box::pin(call(&mut line)).await?;
    let mut host = Box::pin(line.close(&phone, &modem)).await?;
    Box::pin(host.request(&phone, state(SHUT), &[], "close its modem")).await?;
    Ok(c)
}

/// The phone found, the link up and its serial line open.
async fn open(p: &mut Peer) -> Result<Stream, Error> {
    Box::pin(session::discover(p, LOOK)).await?;
    if !Box::pin(p.connect(CONNECT)).await? {
        return Err(Error::Protocol(String::from("the phone was found and did not connect")));
    }
    Box::pin(Stream::open(p, OUR_CLIENT_LSAP + 1, Framing::Serial)).await
}

/// The call on the open line, which is closed after it.
async fn call_on(p: &mut Peer, io: Io, s: Stream) -> Result<Call, Error> {
    let mut line = Infrared { p, io, s, gone: false };
    let c = Box::pin(call(&mut line)).await?;
    Box::pin(line.s.close(line.p)).await?;
    Ok(c)
}

/// The phone's serial line over infrared (IrCOMM).
struct Infrared<'a> {
    p: &'a mut Peer,
    io: Io,
    s: Stream,
    /// The phone closed it.
    gone: bool,
}

impl Line for Infrared<'_> {
    fn io(&self) -> &Io {
        &self.io
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.gone {
            return Err(Error::Closed);
        }
        self.s.send(self.p, bytes)
    }

    async fn receive(&mut self, until: Duration) -> Result<Vec<u8>, Error> {
        if self.gone {
            return Err(Error::Closed);
        }
        let time = until.saturating_sub(self.io.now());
        let (got, gone) = Box::pin(self.s.pump(self.p, time)).await?;
        self.gone = gone;
        if gone && got.is_empty() {
            Err(Error::Closed)
        } else {
            Ok(got)
        }
    }
}

/// The PC with its call, driven by the bytes of a phone in the same process and the phone's time.
pub struct Caller {
    /// The session's link it calls on.
    pub link: LinkId,
    io: Io,
    task: Task<Result<Call, Error>>,
    /// The call, once it is over.
    pub over: Option<Result<Call, Error>>,
}

impl Caller {
    /// A PC that begins its call over infrared at `now`; `seed` chooses its infrared addresses.
    #[must_use]
    pub fn by_infrared(now: Duration, seed: u64) -> Caller {
        let io = Io::new(now);
        let options = Options {
            seed,
            log: None,
            raw: false,
        };
        let p = Box::new(Peer::new(io.clone(), options));
        Caller {
            link: LinkId::IR,
            task: Task::new(over_infrared(p, io.clone())),
            io,
            over: None,
        }
    }

    /// A PC that begins its call over the USB cable at `now`.
    #[must_use]
    pub fn by_usb(now: Duration) -> Caller {
        let io = Io::new(now);
        Caller {
            link: LinkId::USB,
            task: Task::new(over_usb(io.clone())),
            io,
            over: None,
        }
    }

    /// The phone's bytes up to `now`: the PC's.
    pub fn meet(&mut self, now: Duration, heard: &[u8]) -> Vec<u8> {
        if heard.is_empty() {
            self.io.tick(now);
        } else {
            self.io.input(now, heard);
        }
        if self.over.is_none() {
            self.over = self.task.poll(&self.io);
        }
        self.io.output()
    }
}
