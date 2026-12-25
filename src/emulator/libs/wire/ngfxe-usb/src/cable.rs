// SPDX-License-Identifier: MPL-2.0

//! The frames between the phone's end of the cable and the PC: requests one way, results the other.
//!
//! `kind u8`, `len u16` (the body's bytes, little-endian as everything here), the body. A frame may come in pieces. No
//! kind is 0, and a byte 0 where a frame would start is skipped: a PC that comes to a port in the middle of another's
//! frame sends [`RESYNC`] of them first.
//! A pipe is a device address and an endpoint address; a pipe has one request at a time, and a new one takes the place
//! of the one under way. The requests know no deadline: the PC takes back ([`Request::Cancel`]) what it no longer waits
//! for. After the machine is restored or the PC starts, the PC attaches ([`Request::Attach`]): the port then holds no
//! request and says what is plugged in.

use crate::bus::SETUP_LEN;

/// The most data of one request.
pub const DATA_MAX: usize = 2048;
/// The longest frame, its length counted.
pub const FRAME_MAX: usize = 3 + HEAD_MAX + DATA_MAX;
/// The zeros that end any frame cut short.
pub const RESYNC: usize = FRAME_MAX;
/// The longest body before the data.
const HEAD_MAX: usize = 10;

/// What a PC asks of the port.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Request<'a> {
    /// The PC is there: nothing asked before counts, and a device that is set up stays so, its endpoints' next packets
    /// as they were. Answered with [`Report::Port`].
    Attach,
    /// Reset the bus. Answered with [`Report::Reset`] when the device may be asked again.
    Reset,
    /// A control transfer: the SETUP packet, then the data in the direction it names, then the status.
    Control {
        /// The device's address.
        address: u8,
        /// Endpoint 0's packet size.
        packet: u8,
        /// The SETUP packet.
        setup: [u8; SETUP_LEN],
        /// The data to the device; empty where the data comes from it or there is none.
        data: &'a [u8],
    },
    /// Data to a bulk or interrupt endpoint, in packets of its size, a short last one where the data ends. No data is
    /// one empty packet.
    Out {
        /// The endpoint.
        pipe: Pipe,
        /// The data.
        data: &'a [u8],
    },
    /// Up to so many bytes from a bulk or interrupt endpoint, till a packet shorter than its size, or till a bulk one that
    /// has given some has nothing more for a frame.
    In {
        /// The endpoint.
        pipe: Pipe,
        /// The most bytes, a multiple of the packet size.
        most: u16,
    },
    /// The request under way on an endpoint is taken back; it is not answered. A control transfer's is endpoint 0.
    Cancel {
        /// The device's address.
        address: u8,
        /// The endpoint's address.
        endpoint: u8,
        /// Its next packet is DATA0 again: the PC has set the endpoint's configuration or interface, or has ended its
        /// halt \[C:doc: USB 2.0, 9.4.5\].
        afresh: bool,
    },
}

/// An endpoint as a request names it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Pipe {
    /// The device's address.
    pub address: u8,
    /// The endpoint's address, [`crate::bus::TO_HOST`] in it for one to the host.
    pub endpoint: u8,
    /// Its packet size.
    pub packet: u8,
    /// The milliseconds between two tries at an interrupt endpoint; 0 for a bulk one.
    pub interval: u8,
}

/// How a request ended.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Outcome {
    /// Done.
    Done,
    /// The device stalled it.
    Stalled,
    /// The device didn't answer.
    Silent,
    /// The device is gone, or the bus was reset.
    Gone,
    /// The device sent more than was asked.
    TooMuch,
}

/// What the port tells the PC.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Report<'a> {
    /// What the port sees: a device whose pull-up is on, or none. After [`Request::Attach`] and at every change.
    Port {
        /// A device is there.
        connected: bool,
    },
    /// The bus is reset and the device may be asked.
    Reset,
    /// A request ended.
    Ended {
        /// The device's address.
        address: u8,
        /// The endpoint's address; 0 for a control transfer.
        endpoint: u8,
        /// How.
        outcome: Outcome,
        /// The bytes that went to the device.
        sent: u16,
        /// The bytes that came from it.
        data: &'a [u8],
    },
}

mod kind {
    pub(super) const ATTACH: u8 = 1;
    pub(super) const RESET: u8 = 2;
    pub(super) const CONTROL: u8 = 3;
    pub(super) const OUT: u8 = 4;
    pub(super) const IN: u8 = 5;
    pub(super) const CANCEL: u8 = 6;
    pub(super) const PORT: u8 = 0x81;
    pub(super) const WAS_RESET: u8 = 0x82;
    pub(super) const ENDED: u8 = 0x83;
}

impl Outcome {
    /// Its number in the frame.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Outcome::Done => 0,
            Outcome::Stalled => 1,
            Outcome::Silent => 2,
            Outcome::Gone => 3,
            Outcome::TooMuch => 4,
        }
    }

    /// The outcome of a number.
    #[must_use]
    pub const fn of(n: u8) -> Option<Outcome> {
        Some(match n {
            0 => Outcome::Done,
            1 => Outcome::Stalled,
            2 => Outcome::Silent,
            3 => Outcome::Gone,
            4 => Outcome::TooMuch,
            _ => return None,
        })
    }
}

/// The start of a frame whose data follows it: the length, the kind and the body before the data.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Head {
    b: [u8; 3 + HEAD_MAX],
    n: usize,
}

impl Head {
    fn new(kind: u8, body: &[&[u8]], data: usize) -> Head {
        let mut h = Head {
            b: [0; 3 + HEAD_MAX],
            n: 3,
        };
        for &x in body.iter().copied().flatten() {
            if let Some(at) = h.b.get_mut(h.n) {
                *at = x;
                h.n += 1;
            }
        }
        let [l, u] = ((h.n - 3 + data) as u16).to_le_bytes();
        if let Some(start) = h.b.first_chunk_mut::<3>() {
            *start = [kind, l, u];
        }
        h
    }
}

impl core::ops::Deref for Head {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.b.get(..self.n).unwrap_or(&[])
    }
}

/// `data`, cut at [`DATA_MAX`].
fn cut(data: &[u8]) -> &[u8] {
    data.get(..DATA_MAX).unwrap_or(data)
}

impl<'a> Request<'a> {
    /// The frame, as its start and the data after it. Data past [`DATA_MAX`] is left out.
    #[must_use]
    pub fn write(&self) -> (Head, &'a [u8]) {
        let pipe = |p: Pipe| [p.address, p.endpoint, p.packet, p.interval];
        match *self {
            Request::Attach => (Head::new(kind::ATTACH, &[], 0), &[]),
            Request::Reset => (Head::new(kind::RESET, &[], 0), &[]),
            Request::Control {
                address,
                packet,
                setup,
                data,
            } => {
                let data = cut(data);
                (
                    Head::new(kind::CONTROL, &[&[address, packet], &setup], data.len()),
                    data,
                )
            }
            Request::Out { pipe: p, data } => {
                let data = cut(data);
                (Head::new(kind::OUT, &[&pipe(p)], data.len()), data)
            }
            Request::In { pipe: p, most } => (Head::new(kind::IN, &[&pipe(p), &most.to_le_bytes()], 0), &[]),
            Request::Cancel {
                address,
                endpoint,
                afresh,
            } => (
                Head::new(kind::CANCEL, &[&[address, endpoint, u8::from(afresh)]], 0),
                &[],
            ),
        }
    }

    /// The request a whole frame is; `None` for one of a kind not known here, cut short or too long.
    #[must_use]
    pub fn read(frame: &'a [u8]) -> Option<Request<'a>> {
        let (kind, b) = body(frame)?;
        let data = |at: usize| b.get(at..).filter(|d| d.len() <= DATA_MAX);
        let pipe = || {
            b.first_chunk::<4>().map(|&[address, endpoint, packet, interval]| Pipe {
                address,
                endpoint,
                packet,
                interval,
            })
        };
        Some(match kind {
            kind::ATTACH => Request::Attach,
            kind::RESET => Request::Reset,
            kind::CONTROL => {
                let &[address, packet] = b.first_chunk::<2>()?;
                Request::Control {
                    address,
                    packet,
                    setup: *b.get(2..)?.first_chunk::<SETUP_LEN>()?,
                    data: data(2 + SETUP_LEN)?,
                }
            }
            kind::OUT => Request::Out {
                pipe: pipe()?,
                data: data(4)?,
            },
            kind::IN => Request::In {
                pipe: pipe()?,
                most: u16::from_le_bytes(*b.get(4..)?.first_chunk::<2>()?),
            },
            kind::CANCEL => {
                let &[address, endpoint, afresh] = b.first_chunk::<3>()?;
                Request::Cancel {
                    address,
                    endpoint,
                    afresh: afresh != 0,
                }
            }
            _ => return None,
        })
    }
}

impl<'a> Report<'a> {
    /// The frame, as its start and the data after it. Data past [`DATA_MAX`] is left out.
    #[must_use]
    pub fn write(&self) -> (Head, &'a [u8]) {
        match *self {
            Report::Port { connected } => (Head::new(kind::PORT, &[&[u8::from(connected)]], 0), &[]),
            Report::Reset => (Head::new(kind::WAS_RESET, &[], 0), &[]),
            Report::Ended {
                address,
                endpoint,
                outcome,
                sent,
                data,
            } => {
                let data = cut(data);
                let [l, h] = sent.to_le_bytes();
                let body = [address, endpoint, outcome.number(), l, h];
                (Head::new(kind::ENDED, &[&body], data.len()), data)
            }
        }
    }

    /// The report a whole frame is; `None` for one of a kind not known here, cut short or too long.
    #[must_use]
    pub fn read(frame: &'a [u8]) -> Option<Report<'a>> {
        let (kind, b) = body(frame)?;
        Some(match kind {
            kind::PORT => Report::Port {
                connected: *b.first()? != 0,
            },
            kind::WAS_RESET => Report::Reset,
            kind::ENDED => {
                let (&[address, endpoint, outcome, l, h], data) = b.split_first_chunk::<5>()?;
                Report::Ended {
                    address,
                    endpoint,
                    outcome: Outcome::of(outcome)?,
                    sent: u16::from_le_bytes([l, h]),
                    data: Some(data).filter(|d| d.len() <= DATA_MAX)?,
                }
            }
            _ => return None,
        })
    }
}

/// The whole length of the frame that begins with `bytes`, once its first three are there.
#[must_use]
pub fn length(bytes: &[u8]) -> Option<usize> {
    let &[_, l, u] = bytes.first_chunk::<3>()?;
    Some(3 + usize::from(u16::from_le_bytes([l, u])))
}

/// A whole frame's kind and body.
fn body(frame: &[u8]) -> Option<(u8, &[u8])> {
    if length(frame)? != frame.len() {
        return None;
    }
    let (kind, b) = frame.split_first()?;
    Some((*kind, b.get(2..)?))
}
