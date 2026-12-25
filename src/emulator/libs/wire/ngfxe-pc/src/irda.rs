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
pub mod serial;
pub mod serve;
pub mod session;
pub mod sir;
pub mod stream;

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
    folder_put, listen, receive, send,
};

pub use crate::error::Error;
use crate::error::{repr, timed_out};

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

/// Our station's name in discovery and in IAS: what the PC is called over Bluetooth too.
pub const NICKNAME: &str = "ngfxe PC";

/// One IrDA station and the stack behind it.
pub struct Peer {
    // --- the air
    io: Io,
    un: sir::SirUnwrap,
    frames: VecDeque<Vec<u8>>,
    /// When the last frame was heard.
    heard: Duration,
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
    /// The IAS class of the service offered, if any.
    offers: Option<&'static str>,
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
            heard: Duration::ZERO,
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
            offers: None,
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
    /// yet) gets two more seconds. The air is read in slices of at most 50 ms; with [`Duration::MAX`] it waits for a
    /// frame however long that takes.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`] when the far end closed the air.
    pub async fn air_recv(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut deadline = self.io.now().saturating_add(timeout);
        while self.frames.is_empty() {
            let now = self.io.now();
            if now >= deadline {
                return Ok(None);
            }
            let slice = match deadline {
                Duration::MAX => deadline,
                t => t.min(now + Duration::from_millis(50)),
            };
            match self.io.readable(slice).await {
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
        self.heard = self.io.now();
        Ok(Some(f))
    }
}

/// For the stack's own tests: two stations in front of each other, on a clock that goes from one deadline to the next.
#[cfg(test)]
pub(crate) mod air {
    use super::*;
    use crate::io::Task;

    /// A station of the test's, and its port.
    pub(crate) fn station(seed: u64) -> (Io, Peer) {
        let io = Io::new(Duration::ZERO);
        let opts = Options {
            seed,
            log: None,
            raw: false,
        };
        (io.clone(), Peer::new(io, opts))
    }

    /// Runs both ends until the first is done: its result. The second may end before it.
    pub(crate) fn run<T, U>(a: &Io, mut one: Task<T>, b: &Io, mut other: Task<U>) -> T {
        let (mut now, mut over) = (Duration::ZERO, false);
        loop {
            assert!(now < Duration::from_secs(300), "it never ends");
            a.tick(now);
            b.tick(now);
            if let Some(got) = one.poll(a) {
                return got;
            }
            over = over || other.poll(b).is_some();
            let (from_a, from_b) = (a.output(), b.output());
            if from_a.is_empty() && from_b.is_empty() {
                let next = [a.deadline(), b.deadline()].into_iter().flatten().min();
                now = next.unwrap_or(now).max(now + Duration::from_millis(1));
                continue;
            }
            if !from_a.is_empty() {
                b.input(now, &from_a);
            }
            if !from_b.is_empty() {
                a.input(now, &from_b);
            }
        }
    }
}
