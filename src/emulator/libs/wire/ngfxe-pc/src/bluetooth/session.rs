// SPDX-License-Identifier: MPL-2.0

//! What a PC's job does over Bluetooth: find the phone, pair, ask for its services, and use one.
//!
//! A service is always looked up in the phone's own records ([`services`]): the RFCOMM server it is at differs from
//! phone to phone and from build to build. [`Rfcomm`] is the way to one, a [`Line`], and carries OBEX.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_bluetooth::air::{Address, INQUIRY_AGAIN_US};
use ngfxe_bluetooth::hci::error;
use serde::Serialize;

use super::sdp::{self, Answer, Query, Record, Uuid, uuid};
use super::station::State;
use super::{Radio, written};
use crate::error::{Error, Trouble, repr, timed_out};
use crate::files::{FileAnswer, FileStep, Service};
use crate::io::{Ask, Io, Line, secs};
use crate::irda::SendResult;
use crate::mrouter;
use crate::mrouter::calendar::{CalendarAnswer, CalendarStep};
use crate::mrouter::contacts::{ContactAnswer, ContactStep};
use crate::obex::client::{Client, Object, OnLine, Progress};
use crate::obex::files::{PC_SUITE, run, target};
use crate::obex::guess_type;
use crate::sync::{self, Synced};

/// How long a person has to answer the phone's question: whether the PC may connect, and the code.
const PERSON: f64 = 120.0;
/// How long a phone may take over what it does without asking its person.
const MOMENT: f64 = 2.5;
/// How long the phone may take over a name or a record.
const REPLY: f64 = 20.0;
/// How long a phone may take to call back.
const CALL_BACK: f64 = 30.0;

/// A phone found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    /// Its address, `02:00:00:00:C1:0A`.
    pub address: String,
    /// Its name.
    pub name: String,
    /// Its class of device.
    pub class: u32,
    /// It and the PC are paired.
    pub paired: bool,
}

/// A service in the phone's records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offered {
    /// Its name.
    pub name: String,
    /// Its classes' UUIDs.
    pub classes: Vec<String>,
    /// The RFCOMM server it is at.
    pub server: Option<u8>,
}

/// Looks for a phone that shows itself for up to `timeout`, and asks for its name.
///
/// # Errors
///
/// [`Trouble::NotFound`] when none answers.
pub async fn find(io: &Io, radio: &Radio, timeout: Duration) -> Result<Found, Error> {
    let phone = search(io, radio, timeout).await?;
    let known = |f: fn(&super::station::Known) -> Option<String>| {
        radio.with(|s| s.known().find(|(a, _)| *a == phone).and_then(|(_, k)| f(k)))
    };
    radio.with(|s| s.ask_name(phone));
    let name = io.when(io.now() + secs(REPLY), || known(|k| k.name.clone())).await;
    let class = radio.with(|s| s.known().find(|(a, _)| *a == phone).and_then(|(_, k)| k.class));
    let [a, b, c] = class.unwrap_or_default();
    let found = Found {
        address: written(phone),
        name: name.unwrap_or_default(),
        class: u32::from_le_bytes([a, b, c, 0]),
        paired: radio.with(|s| s.paired_with(phone)),
    };
    io.note(&format!("found {} at {}", repr(&found.name), found.address));
    Ok(found)
}

/// Searches until a phone answers.
async fn search(io: &Io, radio: &Radio, timeout: Duration) -> Result<Address, Error> {
    let (from, end) = (io.now(), io.now() + timeout);
    io.note("searching for the phone");
    loop {
        radio.with(super::station::Station::search);
        let next = (io.now() + Duration::from_micros(INQUIRY_AGAIN_US)).min(end);
        let found = || radio.with(|s| s.known().find(|(_, k)| k.found >= Some(from)).map(|(a, _)| a));
        if let Some(a) = io.when(next, found).await {
            return Ok(a);
        }
        if io.now() >= end {
            return Err(Error::Bluetooth(Trouble::NotFound));
        }
    }
}

/// A link with the phone: the one there is, one to a phone met before, or one to a phone the search finds.
///
/// # Errors
///
/// [`Trouble::NotFound`], or [`Trouble::NotTaken`] when it does not take the link.
pub async fn connect(io: &Io, radio: &Radio, timeout: Duration) -> Result<Address, Error> {
    if let Some(a) = radio.with(|s| s.linked()) {
        return Ok(a);
    }
    let met = radio.with(|s| {
        let all = s.known().filter(|(_, k)| k.met()).map(|(a, _)| a);
        all.last()
    });
    let end = io.now() + timeout;
    if let Some(a) = met
        && page(io, radio, a).await
    {
        return Ok(a);
    }
    let a = search(io, radio, end.saturating_sub(io.now()).max(secs(5.0))).await?;
    if page(io, radio, a).await {
        Ok(a)
    } else {
        Err(Error::Bluetooth(Trouble::NotTaken))
    }
}

/// Calls `phone`; whether it took the link.
async fn page(io: &Io, radio: &Radio, phone: Address) -> bool {
    if !radio.with(|s| s.call(phone)) {
        return false;
    }
    let up = || {
        radio.with(|s| {
            if s.busy() {
                s.linked().map(|_| true)
            } else {
                Some(false)
            }
        })
    };
    let up = io.when(io.now() + secs(PERSON), up).await == Some(true);
    if up {
        io.note(&format!("connected to {}", written(phone)));
        // its name, for what is told of it later
        radio.with(|s| s.ask_name(phone));
    }
    up
}

/// Waits until `ready` gives something, for as long as a person may take. A phone that asks its person for the code says
/// so ([`Body::CodeAsked`](ngfxe_bluetooth::air::Body::CodeAsked)); one that takes longer than a moment without it asks
/// whether the PC may connect.
async fn person<T>(io: &Io, radio: &Radio, mut ready: impl FnMut() -> Option<T> + Unpin) -> Option<T> {
    let (mut moment, end) = (io.now() + secs(MOMENT), io.now() + secs(PERSON));
    let asks = || radio.with(|s| s.asks_code());
    let mut told = false;
    let v = loop {
        let (code, late) = (asks(), io.now() >= moment);
        if code {
            io.ask(Some(Ask::Code(radio.with(|s| s.device().code.clone()))));
        } else if late {
            io.ask(Some(Ask::Accept));
        } else if told {
            io.ask(None);
        }
        told = code || late;
        let next = || ready().map(Some).or_else(|| (asks() != code).then_some(None));
        match io.when(if told { end } else { moment.min(end) }, next).await {
            Some(Some(v)) => break Some(v),
            None if io.now() >= end => break None,
            _ => {}
        }
        if code {
            // the code is entered: what comes of it takes a moment
            moment = io.now() + secs(MOMENT);
        }
    };
    if told {
        io.ask(None);
    }
    v
}

/// Why the phone opened nothing for the PC: a pairing it wanted that came to nothing, or its person's no.
fn why(radio: &Radio) -> Error {
    Error::Bluetooth(match radio.with(|s| s.pairing) {
        Some(error::AUTHENTICATION) => Trouble::WrongCode,
        Some(reason) if reason != error::NONE => Trouble::NotPaired,
        _ => Trouble::NotAccepted,
    })
}

/// Waits until the end `id` is open.
async fn opened(io: &Io, radio: &Radio, id: u32) -> bool {
    let state = || radio.with(|s| Some(s.state(id)).filter(|s| *s != State::Opening));
    person(io, radio, state).await == Some(State::Open)
}

/// The phone's records that name `u`, over the link there is.
///
/// # Errors
///
/// The phone's refusal, its silence, or the link's end.
pub async fn records(io: &Io, radio: &Radio, u: Uuid) -> Result<Vec<Record>, Error> {
    let id = radio.with(|s| s.open_sdp()).ok_or(Error::Closed)?;
    let end = End { radio, id };
    if !opened(io, radio, id).await {
        return Err(why(radio));
    }
    let (mut q, first) = Query::new(u);
    let mut ask = first;
    loop {
        radio.with(|s| s.send(end.id, &ask));
        let heard = || {
            radio.with(|s| match s.take(id) {
                None if s.state(id) == State::Closed => Some(None),
                p => p.map(Some),
            })
        };
        let p = io.when(io.now() + secs(REPLY), heard).await;
        let p = p.ok_or_else(|| timed_out("the phone did not answer for its services"))?;
        match q.hears(&p.ok_or(Error::Closed)?) {
            Answer::More(next) => ask = next,
            Answer::Records(r) => return Ok(r),
            Answer::Failed(code) => {
                return Err(Error::Protocol(format!(
                    "the phone's service discovery answered error {code:#06x}"
                )));
            }
        }
    }
}

/// What the phone offers, looked for up to `timeout`: every record under its public browse root, and those of the services a PC uses.
///
/// # Errors
///
/// As [`records`].
pub async fn services(io: &Io, radio: &Radio, timeout: Duration) -> Result<Vec<Offered>, Error> {
    connect(io, radio, timeout).await?;
    let mut all: Vec<Record> = Vec::new();
    // a phone need not list every service under the root: whatever is at an L2CAP channel is one too
    for u in [uuid::BROWSE_ROOT, uuid::L2CAP] {
        for r in records(io, radio, sdp::short(u)).await? {
            if !all.contains(&r) {
                all.push(r);
            }
        }
    }
    let offered: Vec<Offered> = all
        .iter()
        .map(|r| Offered {
            name: r.name(),
            classes: r.classes().iter().map(sdp::text).collect(),
            server: r.channel(),
        })
        .collect();
    for o in &offered {
        io.note(&format!(
            "service {} ({}) at RFCOMM {}",
            repr(&o.name),
            o.classes.join(", "),
            o.server.map_or_else(|| String::from("none"), |c| c.to_string())
        ));
    }
    Ok(offered)
}

/// The PC waits for the code no longer when this is dropped, as when its job is stopped.
struct Asking<'a>(&'a Radio);

impl Drop for Asking<'_> {
    fn drop(&mut self) {
        self.0.with(|s| s.code_asked(false));
    }
}

/// Pairs with the phone, looked for up to `timeout`, by the PC's code: the phone asks its person for it.
///
/// # Errors
///
/// [`Trouble::WrongCode`]; [`Trouble::NotPaired`] when the phone would not, or nobody answers.
pub async fn pair(io: &Io, radio: &Radio, timeout: Duration) -> Result<(), Error> {
    connect(io, radio, timeout).await?;
    let code = radio.with(|s| {
        s.pair();
        s.device().code.clone()
    });
    let _asking = Asking(radio);
    io.note(&format!("enter the code {code} on the phone"));
    io.ask(Some(Ask::Code(code)));
    let outcome = || {
        radio.with(|s| match s.linked() {
            None => Some(s.pairing.unwrap_or(error::CONNECTION_TIMEOUT)),
            Some(_) => s.pairing,
        })
    };
    let paired = io.when(io.now() + secs(PERSON), outcome).await;
    io.ask(None);
    match paired {
        Some(error::NONE) => Ok(()),
        Some(error::AUTHENTICATION) => Err(Error::Bluetooth(Trouble::WrongCode)),
        _ => Err(Error::Bluetooth(Trouble::NotPaired)),
    }
}

/// A job's end of a channel or a line, closed when it is dropped.
#[derive(Debug)]
struct End<'a> {
    radio: &'a Radio,
    id: u32,
}

impl Drop for End<'_> {
    fn drop(&mut self) {
        self.radio.with(|s| s.close(self.id));
    }
}

/// A line to a server of the phone's: bytes each way, closed when it is dropped.
#[derive(Debug)]
pub struct Rfcomm {
    io: Io,
    radio: Radio,
    id: u32,
    /// The phone's service it is to.
    service: Uuid,
    /// It stays open though this is dropped.
    kept: bool,
}

impl Drop for Rfcomm {
    fn drop(&mut self) {
        if !self.kept {
            self.radio.with(|s| s.close(self.id));
        }
    }
}

impl Rfcomm {
    /// The line an earlier job left open to the service of the class `u`, when there is one.
    fn kept(io: &Io, radio: &Radio, u: Uuid) -> Option<Rfcomm> {
        let id = radio.with(|s| s.take_kept(u))?;
        Some(Rfcomm {
            io: io.clone(),
            radio: radio.clone(),
            id,
            service: u,
            kept: false,
        })
    }

    /// Leaves it open for the next job that wants the same service, for a while.
    fn keep(mut self) {
        self.kept = true;
        self.radio.with(|s| s.keep(self.service, self.id));
    }

    /// Opens the service of the class `u`, over the link there is.
    ///
    /// # Errors
    ///
    /// [`Trouble::NoService`]; the phone's no, or its person's; [`Error::Closed`] when it takes the line and lets go of
    /// it at once; as [`records`].
    pub async fn open(io: &Io, radio: &Radio, u: Uuid, name: &str) -> Result<Rfcomm, Error> {
        let all = records(io, radio, u).await?;
        // a search finds a UUID anywhere in a record; the service is the one that has it as its class
        let of_class = all.iter().filter(|r| r.classes().contains(&u));
        let Some(server) = of_class.chain(&all).find_map(Record::channel) else {
            io.note(&format!("the phone has no service for {name}"));
            return Err(Error::Bluetooth(Trouble::NoService));
        };
        io.note(&format!("{name} is at the phone's RFCOMM server {server}"));
        let id = radio.with(|s| s.open_line(server)).ok_or(Error::Closed)?;
        let line = Rfcomm {
            io: io.clone(),
            radio: radio.clone(),
            id,
            service: u,
            kept: false,
        };
        if opened(io, radio, id).await {
            Ok(line)
        } else if radio.with(|s| s.let_go(id)) {
            Err(Error::Closed)
        } else {
            Err(why(radio))
        }
    }
}

impl Line for Rfcomm {
    fn io(&self) -> &Io {
        &self.io
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.radio.with(|s| {
            if s.state(self.id) == State::Closed {
                return Err(Error::Closed);
            }
            s.send(self.id, bytes);
            Ok(())
        })
    }

    async fn receive(&mut self, until: Duration) -> Result<Vec<u8>, Error> {
        let next = || {
            self.radio.with(|s| match s.take(self.id) {
                None if s.state(self.id) == State::Closed => Some(Err(Error::Closed)),
                b => b.map(Ok),
            })
        };
        self.io.when(until, next).await.unwrap_or_else(|| Ok(Vec::new()))
    }

    fn waiting(&self) -> usize {
        self.radio.with(|s| s.waiting(self.id))
    }
}

/// Opens an OBEX session with the phone's `service`, offering packets of `max` bytes.
///
/// # Errors
///
/// The phone has no such service, or refused it; the link's.
pub async fn obex(io: &Io, radio: &Radio, service: &Service, max: u16) -> Result<(OnLine<Rfcomm>, Client), Error> {
    let mut line = OnLine::new(Rfcomm::open(io, radio, class(service), service.name()).await?);
    let client = Client::connect(&mut line, target(service), max).await?;
    Ok((line, client))
}

/// The same by the line an earlier job left open; none when there is none, or the phone ended it since.
async fn again(io: &Io, radio: &Radio, service: &Service, max: u16) -> Option<(OnLine<Rfcomm>, Client)> {
    let mut line = OnLine::new(Rfcomm::kept(io, radio, class(service))?);
    let client = Client::connect(&mut line, target(service), max).await.ok()?;
    Some((line, client))
}

/// The class a service has in the phone's records.
const fn class(service: &Service) -> Uuid {
    match service {
        Service::PcSuite => PC_SUITE,
        Service::FileTransfer => sdp::short(uuid::FILE_TRANSFER),
        Service::ObjectPush => sdp::short(uuid::OBJECT_PUSH),
        Service::MRouter => sdp::short(uuid::SERIAL_PORT),
        Service::Other { uuid, .. } => *uuid,
    }
}

/// `steps` on the phone's contacts with its PC Suite service, the phone looked for up to `timeout`.
///
/// # Errors
///
/// The phone is not there, did not let the PC connect, or does not have the service.
pub async fn contacts(
    io: &Io,
    radio: &Radio,
    steps: &[ContactStep],
    timeout: Duration,
) -> Result<Vec<ContactAnswer>, Error> {
    connect(io, radio, timeout).await?;
    mrouter::contacts::on(Box::pin(serial(io, radio)).await?, 1, steps, timeout).await
}

/// `steps` on the phone's calendar, as [`contacts`].
///
/// # Errors
///
/// As [`contacts`]'s.
pub async fn calendar(
    io: &Io,
    radio: &Radio,
    steps: &[CalendarStep],
    timeout: Duration,
) -> Result<Vec<CalendarAnswer>, Error> {
    connect(io, radio, timeout).await?;
    mrouter::calendar::on(Box::pin(serial(io, radio)).await?, 1, steps, timeout).await
}

/// The line to the phone's PC Suite service. The phone makes it: a line to its serial port only tells it who wants the
/// service, it lets go of that one at once and connects to the serial port of the PC \[C:fw: the 6600's 5.53.0\].
async fn serial(io: &Io, radio: &Radio) -> Result<Rfcomm, Error> {
    let port = Rfcomm {
        io: io.clone(),
        radio: radio.clone(),
        id: radio.with(super::station::Station::offer_serial),
        service: sdp::short(uuid::SERIAL_PORT),
        kept: false,
    };
    let asked = Rfcomm::open(io, radio, sdp::short(uuid::SERIAL_PORT), Service::MRouter.name()).await;
    match asked {
        Ok(_) | Err(Error::Closed) => {}
        Err(e) => return Err(e),
    }
    io.note("waiting for the phone to call back");
    let called = || radio.with(|s| (s.state(port.id) == State::Open).then_some(()));
    let called = io.when(io.now() + secs(CALL_BACK), called).await;
    called.ok_or_else(|| timed_out("the phone took the PC's call and did not call back"))?;
    io.note("the phone is at the PC's serial port");
    Ok(port)
}

/// Pushes `data` as `name` to the phone's Inbox, the phone looked for up to `timeout`.
///
/// # Errors
///
/// The phone is not there, or did not take it.
pub async fn push(
    io: &Io,
    radio: &Radio,
    data: &[u8],
    name: &str,
    mime: Option<&str>,
    timeout: Duration,
    obex_max: usize,
) -> Result<SendResult, Error> {
    let phone = connect(io, radio, timeout).await?;
    let max = u16::try_from(obex_max).unwrap_or(u16::MAX);
    let (mut line, client) = obex(io, radio, &Service::ObjectPush, max).await?;
    let o = Object {
        mime: Some(mime.unwrap_or_else(|| guess_type(name))),
        ..Object::file(name, data)
    };
    let sent = client.put(&mut line, &o, obex_max, Progress::one(data.len())).await?;
    client.disconnect(&mut line).await?;
    let known = radio.with(|s| s.known().find(|(a, _)| *a == phone).and_then(|(_, k)| k.name.clone()));
    Ok(SendResult {
        sent: Some(sent),
        phone_nickname: known.unwrap_or_else(|| written(phone)),
    })
}

/// Does `steps` with the phone's `service` in one session, the phone looked for up to `timeout`. The line under it stays
/// open a while for the next such job.
///
/// # Errors
///
/// The phone is not there, has no such service, or the link ended on the way.
pub async fn files(
    io: &Io,
    radio: &Radio,
    service: &Service,
    steps: &[FileStep],
    timeout: Duration,
    obex_max: usize,
) -> Result<Vec<FileAnswer>, Error> {
    if *service == Service::MRouter {
        connect(io, radio, timeout).await?;
        return mrouter::files::on(Box::pin(serial(io, radio)).await?, 1, steps, timeout).await;
    }
    let max = u16::try_from(obex_max).unwrap_or(u16::MAX);
    let (mut line, client) = if let Some(s) = again(io, radio, service, max).await {
        s
    } else {
        connect(io, radio, timeout).await?;
        obex(io, radio, service, max).await?
    };
    let done = run(&mut line, &client, service, steps, obex_max).await?;
    // the phone writes a file out when the session ends; the line stays, or its person is asked again at each look
    client.disconnect(&mut line).await?;
    line.into_line().keep();
    Ok(done)
}

/// Synchronises `stores` of `service`, which begins under `names`, with the phone, looked for up to `timeout`.
///
/// # Errors
///
/// The phone is not there, did not let the PC connect, has no such service, or went on the way; [`sync::run`]'s.
pub async fn synchronise(
    io: &Io,
    radio: &Radio,
    service: Box<ngfxe_syncml::Service>,
    (stores, names): (&[String], &ngfxe_syncml::Names),
    timeout: Duration,
    obex_max: usize,
) -> Result<Synced, Error> {
    connect(io, radio, timeout).await?;
    let max = u16::try_from(obex_max).unwrap_or(u16::MAX);
    let (mut line, client) = obex(io, radio, &sync::service(), max).await?;
    Box::pin(sync::run(&mut line, client, service, (stores, names), obex_max)).await
}
