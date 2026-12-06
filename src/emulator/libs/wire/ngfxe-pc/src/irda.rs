// SPDX-License-Identifier: MPL-2.0

//! A PC with an IrDA port, in front of the phone's, sans-IO.
//!
//! The emulator carries the SIR bytes of the phone's infrared transceiver on a link: a TCP port (`--ir-tcp`) or the
//! virtual PC. This module is the transceiver at the other end and its stack, from the IrDA specifications.
//!
//! The peer offers 9,600…115,200 bit/s and not 1.152 Mbit/s, so the phone stays in SIR (its MIR path is not
//! modelled). The window is one frame both ways, as the phone's QoS offers, with 3-bit sequence numbers.
//!
//! The air, IrLAP, IrLMP and the session state are one [`Peer`], each layer in its own module. The link's pump hands
//! the peer to a session's stop test ([`lap::Until`]), so a layer above can queue frames while the link waits.

pub mod lap;
pub mod lmp;
pub mod obex;
pub mod session;
pub mod sir;

use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use crate::io::{Io, Wake};
use ngfxe_bytes::hex::HexSpaced;
use ngfxe_digest::mix::SplitMix64;

pub use lmp::Event;
pub use session::{
    Discovery, FolderPutResult, ObexConnection, ReceiveResult, Received, SendResult, Sent, connect_obex, discover,
    folder_put, receive, send,
};

/// Why a flow stopped.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Error {
    /// The phone did not do what the flow waited for; the message says what.
    Timeout(String),
    /// The far end closed the air.
    Closed,
    /// The phone sent something the peer cannot continue from.
    Protocol(String),
    /// The caller's `keep` refused a received object (its message, such as a host file error).
    Keep(String),
    /// The phone's OBEX server refused a folder-browsing request (IrOBEX 1.2 §3.2.1); [`obex::response_words`]
    /// describes the code.
    Refused {
        /// The request: `SETPATH 'predefgames'`, `PUT 'Game.jar'`.
        what: String,
        /// The phone's response code (`0xC3` Forbidden, `0xC4` Not Found …).
        code: u8,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Timeout(s) | Error::Protocol(s) | Error::Keep(s) => f.write_str(s),
            Error::Closed => f.write_str("the emulator closed the air"),
            Error::Refused { what, code } => write!(f, "OBEX {what}: the phone answered {code:#04x}"),
        }
    }
}

impl core::error::Error for Error {}

fn timed_out(s: &str) -> Error {
    Error::Timeout(String::from(s))
}

/// A string quoted for the log: in single quotes (double ones when it holds a single quote and no double), the quote,
/// `\`, `\n`, `\r`, `\t` and control characters escaped.
fn repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(q);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || (0x7F..0xA0).contains(&(c as u32)) => {
                out.push_str(&format!("\\x{:02x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// Where the protocol log goes, a line at a time.
pub use crate::trace::Log;

/// How a peer is set up.
pub struct Options {
    /// Seeds the peer's device and connection addresses.
    pub seed: u64,
    /// The protocol log; `None` is quiet.
    pub log: Option<Log>,
    /// Also logs every byte heard, in hex.
    pub raw: bool,
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("seed", &self.seed)
            .field("log", &self.log.is_some())
            .field("raw", &self.raw)
            .finish()
    }
}

/// Our station's name in discovery and in IAS.
pub const NICKNAME: &str = "ngfxe-peer";

/// One IrDA station and the stack behind it.
pub struct Peer {
    // --- the air
    io: Io,
    un: sir::SirUnwrap,
    frames: VecDeque<Vec<u8>>,
    xbofs: usize,
    raw: bool,
    log: Option<Log>,
    // --- IrLAP
    /// Our device address.
    pub saddr: u32,
    /// The phone's.
    pub daddr: u32,
    /// The connection address.
    pub ca: u8,
    /// We are the primary (we discovered and connected).
    pub primary: bool,
    vs: u8,
    vr: u8,
    unacked: Option<Vec<u8>>,
    txq: VecDeque<Vec<u8>>,
    rxq: VecDeque<Vec<u8>>,
    /// An IrLAP connection is up.
    pub connected: bool,
    /// The phone's QoS parameters, from its SNRM or UA.
    pub peer_qos: BTreeMap<u8, Vec<u8>>,
    /// The phone's discovery information (hints, character set, nickname).
    pub peer_info: Vec<u8>,
    /// The largest I field the phone takes, in bytes.
    pub max_i: usize,
    awaiting: bool,
    f_timer: Duration,
    // --- IrLMP
    conns: BTreeMap<u8, lmp::Conn>,
    /// What IrLMP delivered and a session has not taken yet.
    pub events: Vec<Event>,
    /// The peer's addresses, from [`Options::seed`].
    rng: SplitMix64,
}

impl fmt::Debug for Peer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Peer")
            .field("saddr", &self.saddr)
            .field("daddr", &self.daddr)
            .field("ca", &self.ca)
            .field("primary", &self.primary)
            .field("connected", &self.connected)
            .field("max_i", &self.max_i)
            .finish_non_exhaustive()
    }
}

impl Peer {
    /// A station on `io`.
    #[must_use]
    pub fn new(io: Io, opts: Options) -> Peer {
        let mut rng = SplitMix64(opts.seed);
        let saddr = match rng.next_u32() {
            0 => 1,
            a => a,
        };
        Peer {
            io,
            un: sir::SirUnwrap::new(),
            frames: VecDeque::new(),
            xbofs: sir::XBOFS,
            raw: opts.raw,
            log: opts.log,
            saddr,
            daddr: 0,
            ca: 0,
            primary: false,
            vs: 0,
            vr: 0,
            unacked: None,
            txq: VecDeque::new(),
            rxq: VecDeque::new(),
            connected: false,
            peer_qos: BTreeMap::new(),
            peer_info: Vec::new(),
            max_i: 64,
            awaiting: false,
            f_timer: Duration::from_secs(3),
            conns: BTreeMap::new(),
            events: Vec::new(),
            rng,
        }
    }

    /// The port.
    #[must_use]
    pub fn io(&self) -> &Io {
        &self.io
    }

    /// The clock.
    #[must_use]
    pub fn now(&self) -> Duration {
        self.io.now()
    }

    /// Waits `d` without reading the air; what arrives stays buffered.
    pub async fn sleep(&mut self, d: Duration) {
        let t = self.io.now() + d;
        self.io.until(t).await;
    }

    /// The phone's nickname from its discovery information (after the two hint bytes and the character set).
    #[must_use]
    pub fn phone_nickname(&self) -> String {
        if self.peer_info.len() > 3 {
            self.peer_info[3..].iter().map(|&b| char::from(b)).collect()
        } else {
            String::new()
        }
    }

    // --- the log --------------------------------------------------------------------------------------------------

    /// A line of the protocol log (`   1.234 .. what`), also the job's note.
    pub fn log_info(&mut self, what: &str) {
        let t = self.io.now().as_secs_f64();
        if let Some(l) = self.log.as_mut() {
            l(&format!("{t:8.3} .. {what}"));
        }
        self.io.note(what);
    }

    /// Logs a frame: direction, address and control bytes, the control's name, up to 40 bytes of its information.
    fn log_frame(&mut self, way: &str, a: u8, c: u8, info: &[u8]) {
        let t = self.io.now().as_secs_f64();
        if let Some(l) = self.log.as_mut() {
            let show = &info[..info.len().min(40)];
            l(&format!(
                "{t:8.3} {way} a={a:02X} c={c:02X} {:<10} {}{}",
                lap::name_of(a, c),
                HexSpaced(show),
                if info.len() > 40 { " ..." } else { "" }
            ));
        }
    }

    // --- the air ---------------------------------------------------------------------------------------------------

    /// One frame onto the air: SIR-wrapped behind the extra BOFs.
    pub fn air_send(&mut self, a: u8, c: u8, info: &[u8]) {
        self.log_frame(">>", a, c, info);
        let mut f = Vec::with_capacity(2 + info.len());
        f.push(a);
        f.push(c);
        f.extend_from_slice(info);
        self.io.send(&sir::sir_wrap(&f, self.xbofs));
    }

    /// The next frame heard, or `None` when the air stayed quiet for `timeout`; a frame under way (a BOF heard, no EOF
    /// yet) gets two more seconds. The air is read in slices of at most 50 ms.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`] when the far end closed the air.
    pub async fn air_recv(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut deadline = self.io.now() + timeout;
        while self.frames.is_empty() {
            let now = self.io.now();
            if now >= deadline {
                return Ok(None);
            }
            let slice = (deadline - now).min(Duration::from_millis(50));
            match self.io.readable(now + slice).await {
                Wake::Time => {}
                Wake::Closed => return Err(Error::Closed),
                Wake::Bytes => {
                    let data = self.io.take();
                    if self.raw {
                        self.log_info(&format!("raw << {}", HexSpaced(&data)));
                    }
                    let got = self.un.feed(&data);
                    self.frames.extend(got);
                    if self.un.inside() {
                        deadline = deadline.max(self.io.now() + Duration::from_secs(2));
                    }
                }
            }
        }
        let Some(f) = self.frames.pop_front() else {
            return Ok(None);
        };
        self.log_frame("<<", f[0], f[1], &f[2..]);
        Ok(Some(f))
    }
}
