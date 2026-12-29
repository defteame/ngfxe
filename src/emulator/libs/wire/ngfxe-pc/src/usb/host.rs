// SPDX-License-Identifier: MPL-2.0

//! The PC's port: requests to the phone and their ends ([`Host`]), and the phone found on it ([`Host::phone`]).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_usb::bus::{PACKET_MAX, SETUP_LEN};
use ngfxe_usb::cable::{self, Outcome, Pipe, RESYNC, Report, Request};

use super::descriptor::{self, Configuration, Device, Function, kind};
use crate::error::{Error, repr, timed_out};
use crate::io::{Io, Wake, secs};

/// The address the PC gives the phone, the one device on its port.
pub const ADDRESS: u8 = 1;
/// How long a phone may take over a control transfer \[C:doc: USB 2.0, 9.2.6.1\].
const REQUEST: f64 = 5.0;
/// The tries at setting a phone up.
const TRIES: usize = 3;
/// The words for a phone that went.
const LEFT: &str = "the phone left the USB cable";

/// Standard requests: `bmRequestType` and `bRequest` \[C:doc: USB 2.0, 9.4\].
mod ask {
    pub(super) const SET_ADDRESS: [u8; 2] = [0x00, 5];
    pub(super) const GET_DESCRIPTOR: [u8; 2] = [0x80, 6];
    pub(super) const GET_CONFIGURATION: [u8; 2] = [0x80, 8];
    pub(super) const SET_CONFIGURATION: [u8; 2] = [0x00, 9];
    pub(super) const SET_INTERFACE: [u8; 2] = [0x01, 11];
}

/// A control transfer's SETUP packet: the request `what`, its value, its index and the length of its data.
#[must_use]
pub const fn setup(what: [u8; 2], value: u16, index: u16, len: u16) -> [u8; SETUP_LEN] {
    let ([vl, vh], [il, ih], [ll, lh]) = (value.to_le_bytes(), index.to_le_bytes(), len.to_le_bytes());
    [what[0], what[1], vl, vh, il, ih, ll, lh]
}

/// How a request ended, with what it brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ended {
    /// The endpoint's address; 0 for a control transfer.
    pub(super) endpoint: u8,
    /// How.
    pub(super) outcome: Outcome,
    /// The bytes that came.
    pub(super) data: Vec<u8>,
}

/// The phone as it said it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    /// Its device descriptor.
    pub device: Device,
    /// Its maker, itself and its serial number in words, those it gives.
    pub texts: [Option<String>; 3],
    /// The language of its texts, the first it has; `None`: it has none.
    pub language: Option<u16>,
    /// Its configuration.
    pub configuration: Configuration,
}

/// The PC's port, on the link the cable's frames cross.
#[derive(Debug)]
pub struct Host {
    io: Io,
    /// The bytes of a frame not whole yet.
    part: Vec<u8>,
    /// A reset is over.
    reset: bool,
    /// The requests ended and not looked at.
    ended: Vec<Ended>,
}

impl Host {
    /// The port, taken up: whatever another program asked of it before is over.
    #[must_use]
    pub fn new(io: Io) -> Host {
        io.send(&[0; RESYNC]);
        io.set_connected(None);
        let h = Host {
            io,
            part: Vec::new(),
            reset: false,
            ended: Vec::new(),
        };
        h.ask(&Request::Attach);
        h
    }

    /// The link, for the clock and the job's notes.
    #[must_use]
    pub const fn io(&self) -> &Io {
        &self.io
    }

    /// Asks `r` of the port.
    pub(super) fn ask(&self, r: &Request<'_>) {
        let (head, data) = r.write();
        self.io.send(&head);
        self.io.send(data);
    }

    /// Takes what the port has said.
    fn hear(&mut self) {
        self.part.extend(self.io.take());
        while let Some(n) = cable::length(&self.part).filter(|n| *n <= self.part.len()) {
            let frame: Vec<u8> = self.part.drain(..n).collect();
            match Report::read(&frame) {
                Some(Report::Port { connected }) => self.io.set_connected(Some(connected)),
                Some(Report::Reset) => self.reset = true,
                Some(Report::Ended {
                    endpoint,
                    outcome,
                    data,
                    ..
                }) => self.ended.push(Ended {
                    endpoint,
                    outcome,
                    data: data.to_vec(),
                }),
                None => {}
            }
        }
    }

    /// Waits until `done` finds something in what the port has said, for at most until `until`: `None` then.
    ///
    /// # Errors
    ///
    /// [`Error::Closed`] when the link is over.
    pub(super) async fn until<T>(
        &mut self,
        until: Duration,
        mut done: impl FnMut(&mut Host) -> Option<T>,
    ) -> Result<Option<T>, Error> {
        loop {
            self.hear();
            if let Some(v) = done(self) {
                return Ok(Some(v));
            }
            match self.io.readable(until).await {
                Wake::Bytes => {}
                Wake::Closed => return Err(Error::Closed),
                Wake::Time => return Ok(None),
            }
        }
    }

    /// The end of the request on `endpoint`, if it has ended.
    pub(super) fn end_of(&mut self, endpoint: u8) -> Option<Ended> {
        let i = self.ended.iter().position(|e| e.endpoint == endpoint)?;
        Some(self.ended.remove(i))
    }

    /// A control transfer with the device at `address`: `data` to it, or what it answers.
    ///
    /// # Errors
    ///
    /// The phone refused it, didn't answer or went; `what` names the request.
    async fn control(
        &mut self,
        (address, packet): (u8, u8),
        setup: [u8; SETUP_LEN],
        data: &[u8],
        what: &str,
    ) -> Result<Vec<u8>, Error> {
        self.ended.retain(|e| e.endpoint != 0);
        self.ask(&Request::Control {
            address,
            packet,
            setup,
            data,
        });
        let until = self.io.now() + secs(REQUEST);
        match self.until(until, |h| h.end_of(0)).await? {
            Some(e) => done(&e, what).map(|()| e.data),
            None => Err(timed_out(&format!(
                "the phone did not finish the USB request to {what}"
            ))),
        }
    }

    /// A control transfer with the phone set up as `p`.
    ///
    /// # Errors
    ///
    /// The phone refused it, didn't answer or went; `what` names the request.
    pub async fn request(
        &mut self,
        p: &Phone,
        setup: [u8; SETUP_LEN],
        data: &[u8],
        what: &str,
    ) -> Result<Vec<u8>, Error> {
        self.control((ADDRESS, p.device.packet), setup, data, what).await
    }

    /// Puts interface `number` of `p` into its setting `setting`, its endpoints `pipes` at their start.
    ///
    /// # Errors
    ///
    /// As [`Host::request`]'s.
    pub async fn set_interface(&mut self, p: &Phone, number: u8, setting: u8, pipes: &[Pipe]) -> Result<(), Error> {
        let s = setup(ask::SET_INTERFACE, setting.into(), number.into(), 0);
        self.request(p, s, &[], "choose an interface's setting").await?;
        for p in pipes {
            self.ask(&Request::Cancel {
                address: p.address,
                endpoint: p.endpoint,
                afresh: true,
            });
        }
        Ok(())
    }

    /// The phone on the cable, looked for until `until`: as it was set up before, or set up now.
    ///
    /// # Errors
    ///
    /// No phone came, or it could not be set up.
    pub async fn phone(&mut self, until: Duration) -> Result<Phone, Error> {
        let there = |h: &mut Host| h.io.connected().filter(|c| *c);
        if self.until(until, there).await?.is_none() {
            return Err(timed_out(
                "no phone on the USB cable: the cable is out, or the phone has not turned its USB on yet",
            ));
        }
        let s = setup(ask::GET_CONFIGURATION, 0, 0, 1);
        let known = self
            .control((ADDRESS, PACKET_MAX as u8), s, &[], "say its configuration")
            .await;
        if known.is_ok_and(|c| c.first().is_some_and(|c| *c != 0)) {
            return self.describe().await;
        }
        let mut tries = 1;
        loop {
            match self.enumerate().await {
                Err(Error::Closed) => return Err(Error::Closed),
                Err(_) if tries < TRIES && self.io.connected() == Some(true) => tries += 1,
                r => return r,
            }
        }
    }

    /// The phone reset, given its address and its one configuration.
    async fn enumerate(&mut self) -> Result<Phone, Error> {
        self.reset = false;
        self.ask(&Request::Reset);
        let until = self.io.now() + secs(REQUEST);
        let over = |h: &mut Host| (h.reset || h.io.connected() == Some(false)).then_some(h.reset);
        if self.until(until, over).await? != Some(true) {
            return Err(timed_out(LEFT));
        }
        // its first eight bytes say how long its packets are
        let s = setup(ask::GET_DESCRIPTOR, u16::from(kind::DEVICE) << 8, 0, 8);
        let first = self.control((0, 8), s, &[], "describe itself").await?;
        let packet = first.get(7).copied().filter(|p| matches!(p, 8 | 16 | 32 | 64));
        let packet = packet.ok_or_else(|| odd("its first descriptor"))?;
        let s = setup(ask::SET_ADDRESS, ADDRESS.into(), 0, 0);
        self.control((0, packet), s, &[], "take an address").await?;
        let p = self.describe().await?;
        let s = setup(ask::SET_CONFIGURATION, p.configuration.number.into(), 0, 0);
        self.request(&p, s, &[], "take its configuration").await?;
        let [maker, name, _] = &p.texts;
        self.io.note(&format!(
            "USB: {:04X}:{:04X}, {} {}",
            p.device.vendor,
            p.device.product,
            repr(maker.as_deref().unwrap_or_default()),
            repr(name.as_deref().unwrap_or_default()),
        ));
        Ok(p)
    }

    /// A descriptor of the phone at [`ADDRESS`], up to `len` bytes of it.
    async fn descriptor(&mut self, (kind, n): (u8, u8), language: u16, len: u16, packet: u8) -> Result<Vec<u8>, Error> {
        let s = setup(ask::GET_DESCRIPTOR, u16::from_be_bytes([kind, n]), language, len);
        self.control((ADDRESS, packet), s, &[], "describe itself").await
    }

    /// What the phone at [`ADDRESS`] says of itself.
    async fn describe(&mut self) -> Result<Phone, Error> {
        let b = self
            .descriptor((kind::DEVICE, 0), 0, Device::LEN, PACKET_MAX as u8)
            .await?;
        let device = Device::read(&b).ok_or_else(|| odd("its device descriptor"))?;
        let packet = device.packet;
        let head = self
            .descriptor((kind::CONFIGURATION, 0), 0, Configuration::HEAD, packet)
            .await?;
        let len = Configuration::whole(&head).ok_or_else(|| odd("its configuration's descriptor"))?;
        let b = self.descriptor((kind::CONFIGURATION, 0), 0, len, packet).await?;
        let configuration = Configuration::read(&b).ok_or_else(|| odd("its configuration's descriptor"))?;
        // the texts are for people: a phone without them works
        let mut language = None;
        let mut texts = [const { None }; 3];
        if device.texts != [0; 3]
            && let Ok(l) = self.descriptor((kind::STRING, 0), 0, 255, packet).await
            && let Some(&[_, _, low, high]) = l.first_chunk()
        {
            language = Some(u16::from_le_bytes([low, high]));
        }
        for (to, n) in texts.iter_mut().zip(device.texts) {
            *to = self.text(language, n, packet).await;
        }
        Ok(Phone {
            device,
            texts,
            language,
            configuration,
        })
    }

    /// The phone's text of number `n`, where it has it.
    async fn text(&mut self, language: Option<u16>, n: u8, packet: u8) -> Option<String> {
        let language = language.filter(|_| n != 0)?;
        let b = self.descriptor((kind::STRING, n), language, 255, packet).await.ok()?;
        descriptor::text(&b)
    }

    /// What `p` calls its function `f`, where it says it.
    pub async fn name(&mut self, p: &Phone, f: &Function) -> Option<String> {
        self.text(p.language, f.name, p.device.packet).await
    }
}

/// The phone described itself in a way the PC can't read.
fn odd(what: &str) -> Error {
    Error::Protocol(format!("the phone's USB: {what} makes no sense"))
}

/// Whether the request to `what` was done.
pub(super) fn done(e: &Ended, what: &str) -> Result<(), Error> {
    let why = match e.outcome {
        Outcome::Done => return Ok(()),
        Outcome::Stalled => "the phone refused the USB request to",
        Outcome::Silent => "the phone did not answer the USB request to",
        Outcome::TooMuch => "the phone sent more than was asked in the USB request to",
        Outcome::Gone => return Err(timed_out(LEFT)),
    };
    Err(Error::Protocol(format!("{why} {what}")))
}
