// SPDX-License-Identifier: MPL-2.0

//! A PC with an IrDA port, in front of the phone's, on a socket.
//!
//! `--ir-tcp` puts the air in front of the phone's infrared transceiver on a TCP port: the SIR bytes it sends and
//! hears. This is the other transceiver and the stack behind it: `ngfxe-pc`'s IrPHY SIR framing, IrLAP, IrLMP with
//! IAS, Tiny TP and IrOBEX ([`ngfxe_pc::irda`]) on a [`Wire`] and its clock. It does the two things a phone's user does
//! over infrared: receive what the phone pushes ([`receive`]: Gallery › Options › Send › Via infrared), and push a
//! vCard or a picture to it ([`send`]).
//!
//! A phone that does not answer is [`Error::Timeout`]. The peer offers 9,600 to 115,200 bit/s and not 1.152 Mbit/s,
//! so the phone stays in SIR (its MIR path is not modelled). Window 1 both ways (the phone's QoS offers a window of
//! one frame) and 3-bit sequence numbers.

use std::fmt;
use std::io;
use std::time::Duration;

use ngfxe_pc::io::Io;
use ngfxe_pc::irda::serve::{MROUTER, serve};
pub use ngfxe_pc::irda::{Event, Log, NICKNAME, Options, ReceiveResult, Received, SendResult, Sent, lap, lmp, sir};
use ngfxe_pc::irda::{Peer, session};
use ngfxe_pc::mrouter;
pub use ngfxe_pc::mrouter::Details;
pub use ngfxe_pc::obex;

use crate::drive::drive;
use crate::wire::{TcpWire, Wire};

/// How long [`connect`] keeps trying while the emulator is not listening yet.
pub const CONNECT_PATIENCE: Duration = Duration::from_secs(60);

/// The bytes one read of the air takes at most.
const READ: usize = 4096;

/// The air of `--ir-tcp` at `addr` (`[HOST:]PORT`).
///
/// # Errors
///
/// The host's, when no connection could be made in [`CONNECT_PATIENCE`].
pub fn connect(addr: &str) -> io::Result<TcpWire> {
    TcpWire::connect(addr, CONNECT_PATIENCE)
}

/// Why a flow stopped.
#[derive(Debug)]
pub enum Error {
    /// The phone did not do what the flow waits for.
    Timeout(String),
    /// The emulator closed the air.
    Closed,
    /// The phone sent what the peer cannot go on from.
    Protocol(String),
    /// The phone refused a request: what was asked, and its response code ([`obex::response_words`] has its words).
    Refused(String, u8),
    /// The host's error.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Timeout(s) | Error::Protocol(s) => f.write_str(s),
            Error::Refused(what, code) => {
                write!(
                    f,
                    "{} (its answer to OBEX {what}: {code:#04x})",
                    obex::response_words(*code)
                )
            }
            Error::Closed => f.write_str("the emulator closed the air"),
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

impl From<ngfxe_pc::irda::Error> for Error {
    fn from(e: ngfxe_pc::irda::Error) -> Self {
        match e {
            ngfxe_pc::irda::Error::Timeout(s) | ngfxe_pc::irda::Error::NotFound(s) => Error::Timeout(s),
            ngfxe_pc::irda::Error::Closed => Error::Closed,
            ngfxe_pc::irda::Error::Protocol(s) => Error::Protocol(s),
            // no infrared session says so
            e @ ngfxe_pc::irda::Error::Bluetooth(_) => Error::Protocol(e.to_string()),
            ngfxe_pc::irda::Error::Keep(s) => Error::Io(io::Error::other(s)),
            ngfxe_pc::irda::Error::Refused { what, code } => Error::Refused(what, code),
        }
    }
}

/// Where a received object is kept: its name and bytes in, the path it was written to out.
pub type Keep<'a> = dyn FnMut(&str, &[u8]) -> io::Result<String> + 'a;

/// A PC with IrDA on: the phone discovers us, connects, pushes; each object goes to `keep` when its final PUT is in.
/// `timeout` bounds the whole exchange.
///
/// # Errors
///
/// [`Error::Timeout`] when the phone never looked for a device or never connected, or the link went quiet; the air's;
/// `keep`'s.
pub fn receive<W: Wire>(
    mut wire: W,
    timeout: Duration,
    opts: Options,
    keep: &mut Keep<'_>,
) -> Result<ReceiveResult, Error> {
    let io = Io::new(wire.now());
    let mut p = Peer::new(io.clone(), opts);
    let mut failed: Option<io::Error> = None;
    let mut k = |name: &str, body: &[u8]| -> Result<String, String> {
        keep(name, body).map_err(|e| {
            let why = e.to_string();
            failed = Some(e);
            why
        })
    };
    let mut rx = vec![0u8; READ];
    let r = drive(&mut wire, &io, &mut rx, session::receive(&mut p, timeout, &mut k))?;
    match r {
        Ok(res) => Ok(res),
        Err(ngfxe_pc::irda::Error::Keep(why)) => Err(Error::Io(failed.unwrap_or_else(|| io::Error::other(why)))),
        Err(e) => Err(e.into()),
    }
}

/// A PC that a Symbian phone connects to by itself while its infrared is on (mRouter): waits for the phone to log in,
/// keeps the line for `hold`, and logs it out. `timeout` bounds the login; `log` gets the login's lines, `opts` has the
/// air's.
///
/// # Errors
///
/// [`Error::Timeout`] when the phone never looked for a computer, or did not log in: the message says how far it came;
/// the air's.
pub fn login<W: Wire>(
    mut wire: W,
    timeout: Duration,
    hold: Duration,
    opts: Options,
    log: Option<Log>,
) -> Result<Details, Error> {
    let io = Io::new(wire.now());
    let seed = opts.seed as u32;
    let p = Peer::new(io.clone(), opts);
    let mut rx = vec![0u8; READ];
    let flow = async {
        let deadline = io.now() + timeout;
        let line = Box::pin(serve(p, MROUTER, timeout)).await?;
        let left = deadline.saturating_sub(io.now());
        mrouter::visit(line, mrouter::Options { log, seed }, left, async |s| {
            let d = s.details().cloned().unwrap_or_default();
            s.hold(hold).await?;
            Ok(d)
        })
        .await
    };
    Ok(drive(&mut wire, &io, &mut rx, flow)??)
}

/// Pushes `data` to the phone under the OBEX Name `name` (its Type by the name's extension), in packets of at most
/// `obex_max` bytes (the phone's own limit applies). `timeout` bounds the discovery.
///
/// # Errors
///
/// [`Error::Timeout`] when no device answered the discovery, the phone did not answer SNRM or its IAS names no OBEX
/// server; [`Error::Refused`] when the phone refused the object; the air's.
pub fn send<W: Wire>(
    mut wire: W,
    data: &[u8],
    name: &str,
    timeout: Duration,
    obex_max: usize,
    opts: Options,
) -> Result<SendResult, Error> {
    let io = Io::new(wire.now());
    let mut p = Peer::new(io.clone(), opts);
    let mut rx = vec![0u8; READ];
    Ok(drive(
        &mut wire,
        &io,
        &mut rx,
        session::send(&mut p, data, name, None, timeout, obex_max),
    )??)
}
