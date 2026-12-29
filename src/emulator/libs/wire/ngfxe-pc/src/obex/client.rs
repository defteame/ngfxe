// SPDX-License-Identifier: MPL-2.0

//! The client's side of an OBEX session, one for every link: a [`Carrier`] takes a packet to the phone and brings its
//! answer, and [`Client`] knows the requests.
//!
//! A PUT carries its headers alone in the first packet and the body after, as the phones' own PUTs do: RM-37 answers
//! Bad Request to a first packet that also carries a Body header \[C\]. A directed connection's Connection-Id goes
//! first in every request, and not in the packets that go on with one \[C\].

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_bytes::hex::HexSpaced;
use serde::Serialize;

use super::{Headers, ObexStream, Value, listing};
use crate::error::{Error, repr, timed_out};
use crate::files::Entry;
use crate::io::{Io, Line, secs};

/// How long the phone may take over one answer.
pub const ANSWER: f64 = 120.0;

/// What takes OBEX packets to the phone: a Tiny TP connection, an RFCOMM channel, a USB pipe.
#[allow(
    async_fn_in_trait,
    reason = "polled on the caller's thread, as everything here is: no future crosses one"
)]
pub trait Carrier {
    /// The port, for the clock and the progress.
    fn io(&self) -> &Io;

    /// A line of the protocol log.
    fn log(&mut self, line: &str);

    /// Sends `packet` and waits for the phone's next packet, for at most [`ANSWER`] seconds.
    ///
    /// # Errors
    ///
    /// The link's own.
    async fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>, Error>;
}

/// OBEX over a [`Line`].
#[derive(Debug)]
pub struct OnLine<L> {
    line: L,
    /// How long the phone may take over one answer, in seconds.
    patience: f64,
    stream: ObexStream,
    packets: VecDeque<Vec<u8>>,
}

impl<L: Line> OnLine<L> {
    /// OBEX over `line`.
    #[must_use]
    pub fn new(line: L) -> OnLine<L> {
        OnLine {
            line,
            patience: ANSWER,
            stream: ObexStream::new(),
            packets: VecDeque::new(),
        }
    }

    /// The same, for a phone that may take `seconds` over one answer, not [`ANSWER`].
    #[must_use]
    pub fn patient(self, seconds: f64) -> OnLine<L> {
        OnLine {
            patience: seconds,
            ..self
        }
    }

    /// The line without the session.
    #[must_use]
    pub fn into_line(self) -> L {
        self.line
    }
}

impl<L: Line> Carrier for OnLine<L> {
    fn io(&self) -> &Io {
        self.line.io()
    }

    fn log(&mut self, line: &str) {
        self.io().note(line);
    }

    async fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>, Error> {
        self.line.send(packet)?;
        let mut left = self.line.waiting();
        let mut deadline = self.io().now() + secs(self.patience);
        loop {
            if let Some(p) = self.packets.pop_front() {
                return Ok(p);
            }
            let b = self.line.receive(deadline).await?;
            if !b.is_empty() {
                self.packets.extend(self.stream.feed(&b));
            } else if self.line.waiting() < left {
                // a long packet takes its time on a slow line before the phone can answer it
                left = self.line.waiting();
                deadline = self.io().now() + secs(self.patience);
            } else {
                return Err(timed_out("the phone did not answer"));
            }
        }
    }
}

/// What a PUT sent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Sent {
    /// Its OBEX Name.
    pub name: String,
    /// Its size in bytes.
    pub bytes: usize,
    /// PUT packets, the headers' packet included.
    pub packets: usize,
}

/// An object to PUT.
#[derive(Clone, Copy, Debug)]
pub struct Object<'a> {
    /// Its Name.
    pub name: Option<&'a str>,
    /// Its Type.
    pub mime: Option<&'a str>,
    /// Its Description.
    pub description: Option<&'a str>,
    /// Its Time ([`super::HI_TIME`]).
    pub time: Option<&'a str>,
    /// Its bytes.
    pub data: &'a [u8],
}

impl<'a> Object<'a> {
    /// The file `name`: no Type, the phone knows one by its name.
    #[must_use]
    pub const fn file(name: &'a str, data: &'a [u8]) -> Object<'a> {
        Object {
            name: Some(name),
            mime: None,
            description: None,
            time: None,
            data,
        }
    }
}

/// Progress across a job's files: the earlier files' bytes, and the total.
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    /// The bytes of the files before this one.
    pub before: u64,
    /// The bytes of them all.
    pub total: u64,
}

impl Progress {
    /// One file of `n` bytes.
    #[must_use]
    pub const fn one(n: usize) -> Progress {
        Progress {
            before: 0,
            total: n as u64,
        }
    }
}

/// The Type of PC Suite's request to open a file already on the phone, the file named in its Description
/// \[C:fw: the 7610's 4.0421.4\].
const OPEN_TYPE: &str = "application/vnd.nokia.pcd";
/// What stands before the file's name there.
const OPEN_MARK: &str = ":42";

/// An open session: what the phone answered the CONNECT with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Client {
    /// The CONNECT's response code.
    pub response: u8,
    /// The largest packet the phone takes.
    pub max: usize,
    /// The connection's number, for a directed one.
    pub connection: Option<u32>,
}

impl Client {
    /// CONNECT, offering packets of `max` bytes, to the service `target` names, or to the inbox.
    ///
    /// # Errors
    ///
    /// The phone refused it, or did not answer; the carrier's.
    pub async fn connect<C: Carrier>(c: &mut C, target: Option<&[u8]>, max: u16) -> Result<Client, Error> {
        let [h, l] = max.to_be_bytes();
        let mut body = vec![0x10, 0x00, h, l];
        if let Some(t) = target {
            body.extend(super::bytes(super::HI_TARGET, t));
        }
        let r = c.exchange(&super::packet(super::CONNECT, &body)).await?;
        let max = if r.len() >= 7 {
            usize::from(u16::from_be_bytes([r[5], r[6]]))
        } else {
            255
        };
        let mut connection = None;
        if let Some(t) = target {
            let h = super::headers(r.get(7..).unwrap_or(&[]));
            if let Some(Value::Int(id)) = h.fields.get(&super::HI_CONNECTION_ID) {
                connection = Some(*id);
            }
            let service = if *t == super::FOLDER_BROWSING {
                "the folder-browsing service"
            } else {
                "the service"
            };
            c.log(&format!(
                "OBEX CONNECT to {service}: {:#x}, connection {}, the phone takes {max}-byte packets",
                r[0],
                connection.map_or_else(|| String::from("none"), |c| format!("{c}"))
            ));
            if r[0] != super::SUCCESS {
                return Err(Error::Refused {
                    what: format!("CONNECT to {service}"),
                    code: r[0],
                });
            }
        } else {
            c.log(&format!(
                "OBEX CONNECT: {:#x}, the phone takes {max}-byte packets",
                r[0]
            ));
            if r[0] != super::SUCCESS {
                return Err(timed_out(&format!("OBEX CONNECT refused ({:#x})", r[0])));
            }
        }
        Ok(Client {
            response: r[0],
            max,
            connection,
        })
    }

    /// The Connection-Id header every request of a directed connection starts with; none for the inbox.
    fn id_header(&self) -> Vec<u8> {
        self.connection
            .map(|c| super::connection_id(c).to_vec())
            .unwrap_or_default()
    }

    /// PUTs `o` in packets no larger than `obex_max` or the phone's limit: headers alone first, then the body. Reports
    /// progress after each packet the phone takes.
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when the phone did not take it; the carrier's.
    pub async fn put<C: Carrier>(
        &self,
        c: &mut C,
        o: &Object<'_>,
        obex_max: usize,
        progress: Progress,
    ) -> Result<Sent, Error> {
        let mut head = self.id_header();
        if let Some(name) = o.name {
            head.extend(super::unicode(super::HI_NAME, name));
        }
        if let Some(mime) = o.mime {
            let mut ty = mime.as_bytes().to_vec();
            ty.push(0);
            head.extend(super::bytes(super::HI_TYPE, &ty));
        }
        if let Some(d) = o.description {
            head.extend(super::unicode(super::HI_DESCRIPTION, d));
        }
        head.push(super::HI_LENGTH);
        head.extend_from_slice(&(o.data.len() as u32).to_be_bytes());
        if let Some(t) = o.time {
            head.extend(super::bytes(super::HI_TIME, t.as_bytes()));
        }
        let room = self.max.min(obex_max).saturating_sub(6).max(1);
        let name = o.name.or(o.description).unwrap_or_default();
        let mut pkt = super::packet(super::PUT, &head);
        let (mut rest, mut carries, mut packets) = (o.data, 0, 1);
        let mut done = progress.before;
        let mut last = false;
        loop {
            let r = c.exchange(&pkt).await?;
            let want = if last { super::SUCCESS } else { super::CONTINUE };
            if r[0] != want {
                return Err(Error::Refused {
                    what: format!("PUT {}", repr(name)),
                    code: r[0],
                });
            }
            done += carries as u64;
            c.io().progress(done, progress.total);
            if last {
                break;
            }
            let (piece, tail) = rest.split_at(room.min(rest.len()));
            (rest, carries, last) = (tail, piece.len(), tail.is_empty());
            let (op, hi) = if last {
                (super::PUT_FINAL, super::HI_END_OF_BODY)
            } else {
                (super::PUT, super::HI_BODY)
            };
            pkt = super::packet(op, &super::bytes(hi, piece));
            packets += 1;
        }
        c.log(&format!(
            "OBEX PUT {}: {} byte(s) in {packets} packet(s): success",
            repr(name),
            o.data.len()
        ));
        Ok(Sent {
            name: String::from(name),
            bytes: o.data.len(),
            packets,
        })
    }

    /// A request in one packet, `what` its name in the log; the phone's answer code when it is `Success` or `Created`.
    async fn ask<C: Carrier>(&self, c: &mut C, op: u8, body: &[u8], what: String) -> Result<u8, Error> {
        let r = c.exchange(&super::packet(op, body)).await?;
        c.log(&format!("OBEX {what}: {:#x}", r[0]));
        if r[0] != super::SUCCESS && r[0] != super::CREATED {
            return Err(Error::Refused { what, code: r[0] });
        }
        Ok(r[0])
    }

    /// SETPATH into the subfolder `name`, made when `create`. Returns the phone's answer: `0xA0`, or `0xA1` for a
    /// folder it made.
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when there is no such folder, or none can be made; the carrier's.
    pub async fn enter<C: Carrier>(&self, c: &mut C, name: &str, create: bool) -> Result<u8, Error> {
        let mut body = vec![if create { 0x00 } else { super::SETPATH_NO_CREATE }, 0x00];
        body.extend(self.id_header());
        body.extend(super::unicode(super::HI_NAME, name));
        let what = format!("SETPATH {}{}", if create { "making " } else { "" }, repr(name));
        self.ask(c, super::SETPATH, &body, what).await
    }

    /// SETPATH back to the service's root: an empty Name \[R: IrOBEX 1.2 §3.3.6\].
    ///
    /// # Errors
    ///
    /// As [`Client::enter`].
    pub async fn root<C: Carrier>(&self, c: &mut C) -> Result<u8, Error> {
        let mut body = vec![super::SETPATH_NO_CREATE, 0x00];
        body.extend(self.id_header());
        body.extend_from_slice(&[super::HI_NAME, 0x00, 0x03]);
        self.ask(c, super::SETPATH, &body, String::from("SETPATH to the root"))
            .await
    }

    /// Goes from the root into `folder` (`E:/Images`, its parts between `/` or `\`), whose parts are made where they are
    /// missing when `make`; an empty one is the root.
    ///
    /// # Errors
    ///
    /// As [`Client::enter`].
    pub async fn go<C: Carrier>(&self, c: &mut C, folder: &str, make: bool) -> Result<(), Error> {
        self.root(c).await?;
        for part in folder.split(['/', '\\']).filter(|p| !p.is_empty()) {
            match self.enter(c, part, false).await {
                Err(Error::Refused { .. }) if make => self.enter(c, part, true).await?,
                r => r?,
            };
        }
        Ok(())
    }

    /// GETs what `head` asks for, whole; `None` when it is more than `limit` bytes, the rest not fetched.
    async fn fetch<C: Carrier>(
        &self,
        c: &mut C,
        head: &[u8],
        limit: usize,
        what: String,
    ) -> Result<Option<Vec<u8>>, Error> {
        let mut first = self.id_header();
        first.extend_from_slice(head);
        let mut pkt = super::packet(super::GET, &first);
        let next = super::packet(super::GET, &self.id_header());
        let mut out = Vec::new();
        let mut total = 0u64;
        loop {
            let r = c.exchange(&pkt).await?;
            if r[0] != super::SUCCESS && r[0] != super::CONTINUE {
                c.log(&format!("OBEX {what}: {:#x}", r[0]));
                return Err(Error::Refused { what, code: r[0] });
            }
            let Headers { fields, body } = super::headers(&r[3..]);
            if let Some(Value::Int(n)) = fields.get(&super::HI_LENGTH) {
                total = u64::from(*n);
            }
            out.extend(body.unwrap_or_default());
            if out.len() > limit || total > limit as u64 {
                if r[0] == super::CONTINUE {
                    let _ = c.exchange(&super::packet(super::ABORT, &self.id_header())).await?;
                }
                c.log(&format!("OBEX {what}: more than {limit} bytes, left there"));
                return Ok(None);
            }
            if total > 0 {
                c.io().progress(out.len() as u64, total.max(out.len() as u64));
            }
            if r[0] == super::SUCCESS {
                c.log(&format!("OBEX {what}: {} byte(s)", out.len()));
                return Ok(Some(out));
            }
            pkt.clone_from(&next);
        }
    }

    /// GETs the file `name` of the folder it is in; `None` when it is more than `limit` bytes.
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when there is none; the carrier's.
    pub async fn get<C: Carrier>(&self, c: &mut C, name: &str, limit: usize) -> Result<Option<Vec<u8>>, Error> {
        let head = super::unicode(super::HI_NAME, name);
        self.fetch(c, &head, limit, format!("GET {}", repr(name))).await
    }

    /// GETs the object of the type `mime`, whole.
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when the phone has none to give; the carrier's.
    pub async fn get_type<C: Carrier>(&self, c: &mut C, mime: &str) -> Result<Vec<u8>, Error> {
        let mut ty = mime.as_bytes().to_vec();
        ty.push(0);
        let head = super::bytes(super::HI_TYPE, &ty);
        let got = self.fetch(c, &head, usize::MAX, format!("GET {mime}")).await?;
        Ok(got.unwrap_or_default())
    }

    /// What is in the folder it is in.
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when the phone does not say; the carrier's.
    pub async fn list<C: Carrier>(&self, c: &mut C) -> Result<Vec<Entry>, Error> {
        let xml = self.get_type(c, "x-obex/folder-listing").await?;
        Ok(listing::read(&xml))
    }

    /// The phone's description of itself, its capability object (XML).
    ///
    /// # Errors
    ///
    /// As [`Client::list`].
    pub async fn capability<C: Carrier>(&self, c: &mut C) -> Result<Vec<u8>, Error> {
        self.get_type(c, "x-obex/capability").await
    }

    /// Deletes `name` of the folder it is in: a PUT without a body \[R: IrOBEX 1.2 §3.3.3.6\].
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when the phone does not; the carrier's.
    pub async fn delete<C: Carrier>(&self, c: &mut C, name: &str) -> Result<(), Error> {
        let mut body = self.id_header();
        body.extend(super::unicode(super::HI_NAME, name));
        self.ask(c, super::PUT_FINAL, &body, format!("DELETE {}", repr(name)))
            .await?;
        Ok(())
    }

    /// Has the phone open the file `name` of the folder it is in, as its own file list does: an archive (`.sis`,
    /// `.jar`) starts its installation \[C:fw\].
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when the phone does not; the carrier's.
    pub async fn open<C: Carrier>(&self, c: &mut C, name: &str) -> Result<(), Error> {
        let description = format!("{OPEN_MARK}{name}");
        let o = Object {
            name: None,
            mime: Some(OPEN_TYPE),
            description: Some(&description),
            time: None,
            data: &[],
        };
        self.put(c, &o, usize::MAX, Progress::one(0)).await?;
        Ok(())
    }

    /// DISCONNECT.
    ///
    /// # Errors
    ///
    /// The carrier's.
    pub async fn disconnect<C: Carrier>(&self, c: &mut C) -> Result<(), Error> {
        c.exchange(&super::packet(super::DISCONNECT, &self.id_header())).await?;
        Ok(())
    }
}

/// A packet's beginning for the log.
#[must_use]
pub fn outline(way: &str, pkt: &[u8]) -> String {
    let more = if pkt.len() > 24 { " ..." } else { "" };
    format!(
        "OBEX {way} {}{more} ({} bytes)",
        HexSpaced(&pkt[..pkt.len().min(24)]),
        pkt.len()
    )
}
