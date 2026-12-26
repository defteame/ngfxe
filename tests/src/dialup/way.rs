// SPDX-License-Identifier: MPL-2.0

//! The line a PC has to the phone's modem over infrared, with the [`call`] over it; and the PC beside a phone that runs
//! in the same process ([`Caller`]).

use std::time::Duration;

use ngfxe_pc::io::{Line, Task};
use ngfxe_pc_tcp::engine::{Error, Framing, Io, OUR_CLIENT_LSAP, Options, Peer, Stream, session};

use super::call::{Call, call};

/// How long the PC looks for the phone, and how long it waits for the connection.
const LOOK: Duration = Duration::from_secs(60);
const CONNECT: Duration = Duration::from_secs(20);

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

/// The PC with its call, driven by the infrared of a phone in the same process and the phone's time.
pub struct Caller {
    io: Io,
    task: Task<Result<Call, Error>>,
    /// The call, once it is over.
    pub over: Option<Result<Call, Error>>,
}

impl Caller {
    /// A PC that begins its call at `now`; `seed` chooses its infrared addresses.
    #[must_use]
    pub fn new(now: Duration, seed: u64) -> Caller {
        let io = Io::new(now);
        let options = Options {
            seed,
            log: None,
            raw: false,
        };
        let p = Box::new(Peer::new(io.clone(), options));
        let task = Task::new(over_infrared(p, io.clone()));
        Caller { io, task, over: None }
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
