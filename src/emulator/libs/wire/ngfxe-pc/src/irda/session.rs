// SPDX-License-Identifier: MPL-2.0

//! Infrared from the PC's side: receiving what the phone sends (Gallery › Options › Send › Via infrared), pushing to
//! it, and the PC's jobs.
//!
//! [`send`] runs [`discover`], the IrLAP connection, the IAS query, Tiny TP and OBEX CONNECT, the PUT and the close, in
//! that order. A PUT carries its headers alone in the first packet and the body after, as the phone's own PUT does:
//! RM-37 answers Bad Request to a first packet that also carries a Body header.
//!
//! **Folder browsing** as measured on the six builds (\[C\]; IrOBEX 1.2 §9.1.2 \[R\]):
//!
//! 1. CONNECT `80 00 1A 10 00 04 00` with the Folder Browsing Target (`46 00 13` and the UUID,
//!    [`obex::FOLDER_BROWSING`]): `A0`, the phone's packet size, a Connection-Id (`CB`) and a Who (`4A`); every later
//!    request carries the Connection-Id first;
//! 2. SETPATH `85`, flags `02` (do not create), constants `00`, a Name, per folder of the path (aliases `predefjava`,
//!    `predefgames` …): `A0` each;
//! 3. SETPATH, flags `00`, the name of the folder to make (a suite's own): `A1` created (`A0` on 06.34);
//! 4. PUT each file: Name and Length alone in the first packet (no Type: the phone types a file by its name): `90`;
//!    then its bytes in Body packets no larger than the phone's size, the last an End of Body with PUT's final bit:
//!    `90` until the final `A0`;
//! 5. DISCONNECT `81`: `A0`; then Tiny TP's and IrLMP's disconnection, and two seconds later IrLAP's.
//!
//! The phone shows nothing and asks nothing. Any other answer is a refusal ([`Error::Refused`], with the request and
//! its response code); files put before it stay on the phone.

use alloc::boxed::Box;
use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::cell::Cell;
use core::time::Duration;

use serde::Serialize;

use super::lap::Slots;
use super::lmp::{IAS_GETVALUEBYCLASS, IAS_LSAP, LM_CONNECT, LM_DISC, OBEX_LSAP, OUR_CLIENT_LSAP, TTP_CONNECT, pdu};
use super::stream::{Framing, Stream};
use super::{Error, Event, Peer, repr, timed_out};
use crate::io::{Arrival, Io, secs};
pub use crate::obex::client::Sent;
use crate::obex::client::{ANSWER, Carrier, Client, Object, Progress, outline};
pub use crate::obex::server::Received;
use crate::obex::server::{Happened, Inbox};
use crate::obex::{self, ObexStream};
use crate::sync::{self, Synced};
use ngfxe_bytes::hex::HexSpaced;
use ngfxe_phonet::fbus::{DEV_PC, DEV_PHONE};

/// The first byte of a Phonet message over infrared, as FBUS has its frame id \[C:run\].
const PHONET_MEDIUM: u8 = 0x14;

/// What [`receive`] got.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ReceiveResult {
    /// The objects, in arrival order.
    pub received: Vec<Received>,
    /// The phone's nickname.
    pub phone_nickname: String,
}

/// What [`send`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct SendResult {
    /// The object, once the phone took it.
    pub sent: Option<Sent>,
    /// The phone's nickname.
    pub phone_nickname: String,
}

/// What [`discover`] found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Discovery {
    /// The phone's device address, `0x…`.
    pub address: String,
    /// Its nickname.
    pub phone_nickname: String,
    /// Its hint bytes, in hex (`b1 20`: PDA/palmtop, telephony, IrCOMM; IrOBEX …, IrLMP Annex H).
    pub hints: String,
}

/// What [`folder_put`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FolderPutResult {
    /// The phone's nickname.
    pub phone_nickname: String,
    /// The folder-browsing service's Connection-Id.
    pub connection: Option<u32>,
    /// The largest OBEX packet the phone takes.
    pub max_packet: usize,
    /// The folders entered, in order.
    pub path: Vec<String>,
    /// The folder made there: its name, and the phone's answer (`0xA1` created; `0xA0` on 06.34).
    pub made: Option<(String, u8)>,
    /// The files put, in order.
    pub put: Vec<Sent>,
}

/// What [`connect_obex`] did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ObexConnection {
    /// The phone's nickname.
    pub phone_nickname: String,
    /// The phone's OBEX server LSAP, from its IAS.
    pub lsap: u8,
    /// The CONNECT's response code (0xA0: success).
    pub response: u8,
    /// The largest OBEX packet the phone takes.
    pub max_packet: usize,
}

/// Stores a received object: name and bytes in, the path written (or an error) out.
pub type Keep<'a> = dyn FnMut(&str, &[u8]) -> Result<String, String> + 'a;

/// How long the phone may say nothing before the connection counts as lost (IrLAP's disconnect threshold).
const GONE: Duration = Duration::from_secs(12);
/// How long after its last request to our OBEX server a connected phone still counts as doing something with us.
const IDLE: Duration = Duration::from_secs(10);
/// How long the link stays once its last service is closed, as in a computer's own stack (Linux's `LM_IDLE_TIMEOUT`
/// \[R\]). The phone opens its server for the next one meanwhile: the 9500 takes a tenth of a second for it, and
/// where the link ends within that it says "Unknown error" and has no server until its infrared is switched off and on
/// \[C:run\].
const UNUSED: Duration = Duration::from_secs(2);

/// Acts as a PC with IrDA on: the phone discovers us, connects and pushes; `keep` gets each object after its final
/// PUT. `timeout` bounds the whole exchange. A phone that connects and opens no OBEX only looked at what we have, as the
/// 6600 does by itself while its infrared is on \[C:run\]: we listen on.
///
/// # Errors
///
/// [`Error::Timeout`] when the phone never looked for a device, never connected, or went quiet; the air's errors;
/// `keep`'s, as [`Error::Keep`].
pub async fn receive(p: &mut Peer, timeout: Duration, keep: &mut Keep<'_>) -> Result<ReceiveResult, Error> {
    let mut res = ReceiveResult::default();
    let deadline = p.now() + timeout;
    let mut connected = false;
    p.log_info("listening for the phone's discovery");
    while p.answer(deadline.saturating_sub(p.now())).await? {
        connected = true;
        res.phone_nickname = p.phone_nickname();
        let line = format!("IrLAP connected to {}", repr(&res.phone_nickname));
        p.log_info(&line);
        if take(p, deadline, &mut res.received, keep).await? {
            return Ok(res);
        }
        p.log_info("it only looked at our services; listening on");
    }
    if connected {
        Ok(res)
    } else if p.daddr != 0 {
        Err(timed_out("the phone discovered us but never connected"))
    } else {
        Err(timed_out("the phone never looked for a device"))
    }
}

/// Answers what the phone asks of our OBEX server; `on` gets each request after its answer. A phone that closes the
/// channel without a DISCONNECT is as one that sent it.
fn answer_requests(
    p: &mut Peer,
    inbox: &mut Inbox,
    on: &mut dyn FnMut(&mut Peer, Happened) -> Result<(), Error>,
) -> Result<(), Error> {
    p.lmp_take()?;
    while !p.events.is_empty() {
        match p.events.remove(0) {
            Event::Data(OBEX_LSAP, d) => {
                for (answer, what) in inbox.feed(&d) {
                    p.ttp_send(OBEX_LSAP, &answer)?;
                    on(p, what)?;
                }
            }
            Event::Disconnected(OBEX_LSAP) => {
                *inbox = Inbox::new();
                on(p, Happened::Disconnected)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Takes what the phone pushes over the connected link `p` until it closes OBEX or the link; whether it opened OBEX.
async fn take(
    p: &mut Peer,
    deadline: Duration,
    received: &mut Vec<Received>,
    keep: &mut Keep<'_>,
) -> Result<bool, Error> {
    let (mut opened, done) = (false, Cell::new(false));
    let mut inbox = Inbox::new();
    let mut on = |p: &mut Peer, what: Happened| -> Result<(), Error> {
        match what {
            Happened::Connected(None) => return Err(Error::Protocol(String::from("a short OBEX CONNECT"))),
            Happened::Connected(Some((version, max))) => {
                opened = true;
                p.log_info(&format!("OBEX CONNECT version {version:#x}, max packet {max}"));
            }
            Happened::Object(mut o) => {
                o.path = keep(&o.name, &o.body).map_err(Error::Keep)?;
                p.log_info(&format!(
                    "OBEX PUT {}: {} byte(s) -> {}",
                    repr(&o.name),
                    o.bytes,
                    o.path
                ));
                received.push(o);
            }
            Happened::Disconnected => done.set(true),
            Happened::Part { .. } | Happened::GivenUp(_) | Happened::Other(_) => {}
        }
        Ok(())
    };
    let left = deadline.saturating_sub(p.now()).max(secs(1.0));
    p.pump(
        &mut |p: &mut Peer| {
            answer_requests(p, &mut inbox, &mut on)?;
            Ok(done.get() || !p.connected)
        },
        left,
    )
    .await?;
    // let the phone close its side
    match p
        .pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                Ok(!p.connected)
            },
            secs(5.0),
        )
        .await
    {
        Ok(()) | Err(Error::Timeout(_)) => Ok(opened),
        Err(e) => Err(e),
    }
}

/// A PC with its infrared on: it is there for the phone for as long as it is polled. It answers the phone's searches,
/// lets it connect and takes the files it pushes ([`Io::arrive`]), one connection after the other. While the phone does
/// something with us the port is held ([`Io::hold`]). It ends only with the air.
pub async fn listen(p: &mut Peer) -> Error {
    loop {
        let ended = match p.answer(Duration::MAX).await {
            Ok(_) => {
                p.io().hold(true);
                serve(p).await
            }
            Err(e) => Err(e),
        };
        p.connected = false;
        p.io().break_off(match &ended {
            Err(Error::Timeout(why)) => why,
            _ => "the phone broke off the connection",
        });
        p.io().hold(false);
        if let Err(e @ Error::Closed) = ended {
            return e;
        }
    }
}

/// Takes what the phone pushes over the connected link `p` until the phone ends the link or is gone.
async fn serve(p: &mut Peer) -> Result<(), Error> {
    let mut inbox = Inbox::new();
    let mut last = p.now();
    while p.connected {
        let mut on = |p: &mut Peer, what: Happened| -> Result<(), Error> {
            last = p.now();
            match what {
                Happened::Part { name, done, length } => p.io().arrive(Arrival::Coming {
                    name,
                    done: done as u64,
                    total: length.map(u64::from),
                }),
                Happened::Object(o) => p.io().arrive(o.into()),
                Happened::Disconnected | Happened::GivenUp(_) => {
                    p.io().break_off("the phone stopped sending it");
                }
                Happened::Connected(_) | Happened::Other(_) => {}
            }
            Ok(())
        };
        let mut step = |p: &mut Peer| {
            answer_requests(p, &mut inbox, &mut on)?;
            Ok(!p.connected)
        };
        match p.pump(&mut step, secs(1.0)).await {
            Ok(()) | Err(Error::Timeout(_)) => {}
            Err(e) => return Err(e),
        }
        if p.now().saturating_sub(p.heard) >= GONE {
            return Err(timed_out("the phone is out of reach"));
        }
        let busy = p.io().coming() || p.now().saturating_sub(last) < IDLE;
        p.io().hold(busy);
    }
    Ok(())
}

/// The phone's OBEX server over Tiny TP.
#[derive(Debug)]
struct Tp<'a> {
    p: &'a mut Peer,
    lsap: u8,
    answers: &'a mut VecDeque<Vec<u8>>,
    stream: &'a mut ObexStream,
}

impl Carrier for Tp<'_> {
    fn io(&self) -> &Io {
        self.p.io()
    }

    fn log(&mut self, line: &str) {
        self.p.log_info(line);
    }

    async fn exchange(&mut self, pkt: &[u8]) -> Result<Vec<u8>, Error> {
        let (lsap, answers, stream) = (self.lsap, &mut *self.answers, &mut *self.stream);
        self.p.log_info(&outline(">>", pkt));
        self.p.ttp_send(lsap, pkt)?;
        self.p
            .pump(
                &mut |p: &mut Peer| {
                    p.lmp_take()?;
                    let mut i = 0;
                    while i < p.events.len() {
                        match &p.events[i] {
                            Event::Data(l, _) if *l == lsap => {
                                if let Event::Data(_, d) = p.events.remove(i) {
                                    answers.extend(stream.feed(&d));
                                }
                            }
                            Event::Disconnected(l) if *l == lsap => {
                                return Err(timed_out("the phone closed the OBEX connection"));
                            }
                            // what else the phone does on the link is not this session's
                            _ => i += 1,
                        }
                    }
                    p.flush(lsap);
                    Ok(!answers.is_empty())
                },
                secs(ANSWER),
            )
            .await?;
        let a = self
            .answers
            .pop_front()
            .ok_or_else(|| Error::Protocol(String::from("the link closed before the phone answered")))?;
        self.p
            .log_info(&format!("OBEX << {}", HexSpaced(&a[..a.len().min(24)])));
        Ok(a)
    }
}

/// Looks for the phone for up to `timeout` (6 slots a round, IrLAP §6.11) and reports what it found.
///
/// # Errors
///
/// [`Error::NotFound`] when no device answered (is infrared on?); the air's.
pub async fn discover(p: &mut Peer, timeout: Duration) -> Result<Discovery, Error> {
    let deadline = p.now() + timeout;
    p.log_info("looking for the phone");
    if !p.discover(deadline.saturating_sub(p.now()), Slots::Six).await? {
        return Err(Error::NotFound(String::from(
            "no device answered the discovery (is infrared on?)",
        )));
    }
    let phone_nickname = p.phone_nickname();
    let hints: String = p.peer_info.iter().take(2).map(|b| format!("{b:02x}")).collect();
    let line = format!("found {:#010x} {}, hints {hints}", p.daddr, repr(&phone_nickname));
    p.log_info(&line);
    Ok(Discovery {
        address: format!("{:#010x}", p.daddr),
        phone_nickname,
        hints: HexSpaced(&p.peer_info[..p.peer_info.len().min(2)]).to_string(),
    })
}

/// An open OBEX session.
#[derive(Debug)]
struct Session {
    phone_nickname: String,
    lsap: u8,
    obex_lsap: u8,
    client: Client,
    answers: VecDeque<Vec<u8>>,
    stream: ObexStream,
}

impl Session {
    /// What takes its requests to the phone.
    fn over<'a>(&'a mut self, p: &'a mut Peer) -> (Tp<'a>, &'a Client) {
        let tp = Tp {
            p,
            lsap: self.lsap,
            answers: &mut self.answers,
            stream: &mut self.stream,
        };
        (tp, &self.client)
    }
}

/// Asks the phone's IAS, over the connected link `p`, where the first of `classes` it knows is: the service's LSAP, or
/// `None` when it knows none of them.
pub(super) async fn service(p: &mut Peer, classes: &[&str]) -> Result<Option<u8>, Error> {
    p.new_conn(OUR_CLIENT_LSAP, IAS_LSAP, false);
    p.send_ctrl(IAS_LSAP, OUR_CLIENT_LSAP, LM_CONNECT, 0, &[]);
    p.pump(
        &mut |p: &mut Peer| {
            p.lmp_take()?;
            Ok(p.conn(OUR_CLIENT_LSAP).is_some_and(|c| c.up))
        },
        secs(60.0),
    )
    .await?;
    let mut at = None;
    for &class in classes {
        let attr = "IrDA:TinyTP:LsapSel";
        let mut q = vec![0x80 | IAS_GETVALUEBYCLASS, class.len() as u8];
        q.extend_from_slice(class.as_bytes());
        q.push(attr.len() as u8);
        q.extend_from_slice(attr.as_bytes());
        p.queue(pdu(IAS_LSAP, OUR_CLIENT_LSAP, &q, false));
        let mut got: Vec<Vec<u8>> = Vec::new();
        p.pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                let mut i = 0;
                while i < p.events.len() {
                    if matches!(&p.events[i], Event::Data(l, _) if *l == OUR_CLIENT_LSAP) {
                        if let Event::Data(_, d) = p.events.remove(i) {
                            got.push(d);
                        }
                    } else {
                        i += 1;
                    }
                }
                Ok(!got.is_empty())
            },
            secs(60.0),
        )
        .await?;
        let a = got
            .into_iter()
            .next()
            .ok_or_else(|| Error::Protocol(String::from("the link closed before the phone's IAS answered")))?;
        let line = format!("IAS {}: {}", repr(class), HexSpaced(&a));
        p.log_info(&line);
        if a.len() >= 10 && a[1] == 0x00 && a[6] == 0x01 {
            let v = obex::be(&a[7..a.len().min(11)]);
            at = Some(u8::try_from(v).map_err(|_| Error::Protocol(format!("the phone's IAS names LSAP {v:#x}")))?);
            break;
        }
    }
    if at.is_some() {
        p.send_ctrl(IAS_LSAP, OUR_CLIENT_LSAP, LM_DISC, 0x01, &[]);
    }
    Ok(at)
}

/// Finds the phone, connects IrLAP, asks its IAS for the OBEX server, connects Tiny TP to it and sends OBEX CONNECT.
async fn open(p: &mut Peer, timeout: Duration) -> Result<Session, Error> {
    open_to(p, timeout, None).await
}

/// [`open`] with a CONNECT to the service `target` (folder browsing), else to the inbox.
async fn open_to(p: &mut Peer, timeout: Duration, target: Option<&[u8]>) -> Result<Session, Error> {
    let found = link(p, timeout).await?;
    obex_to(p, found, target).await
}

/// Finds the phone and connects IrLAP.
async fn link(p: &mut Peer, timeout: Duration) -> Result<Discovery, Error> {
    let found = discover(p, timeout).await?;
    if !p.connect(secs(20.0)).await? {
        return Err(timed_out("the phone did not answer SNRM"));
    }
    Ok(found)
}

/// [`open_to`] on the link to the phone `found`.
async fn obex_to(p: &mut Peer, found: Discovery, target: Option<&[u8]>) -> Result<Session, Error> {
    // IAS: where is the phone's OBEX server?
    let Some(obex_lsap) = service(p, Framing::Obex.classes()).await? else {
        return Err(timed_out("the phone's IAS names no OBEX server"));
    };
    // Tiny TP to the phone's OBEX
    let lsap = OUR_CLIENT_LSAP + 1;
    p.new_conn(lsap, obex_lsap, true).recv_credit = 14;
    p.send_ctrl(obex_lsap, lsap, LM_CONNECT, 0, &TTP_CONNECT);
    p.pump(
        &mut |p: &mut Peer| {
            p.lmp_take()?;
            Ok(p.conn(lsap).is_some_and(|c| c.up))
        },
        secs(60.0),
    )
    .await?;
    let mut answers = VecDeque::new();
    let mut stream = ObexStream::new();
    let mut tp = Tp {
        p,
        lsap,
        answers: &mut answers,
        stream: &mut stream,
    };
    // the measured CONNECT to folder browsing offers 1,024-byte packets
    let max = if target.is_some() { 0x0400 } else { 0x0800 };
    let client = Client::connect(&mut tp, target, max).await?;
    Ok(Session {
        phone_nickname: found.phone_nickname,
        lsap,
        obex_lsap,
        client,
        answers,
        stream,
    })
}

/// OBEX DISCONNECT, then Tiny TP's, IrLMP's and IrLAP's disconnection.
async fn close(p: &mut Peer, s: &mut Session) -> Result<(), Error> {
    let (mut tp, client) = s.over(p);
    client.disconnect(&mut tp).await?;
    leave(p, s).await
}

/// Tiny TP's and IrLMP's disconnection, OBEX's own said already; then the link's.
async fn leave(p: &mut Peer, s: &Session) -> Result<(), Error> {
    p.send_ctrl(s.obex_lsap, s.lsap, LM_DISC, 0x01, &[]);
    p.pump(
        &mut |p: &mut Peer| {
            p.lmp_take()?;
            Ok(p.tx_idle())
        },
        secs(10.0),
    )
    .await?;
    let_go(p).await
}

/// IrLAP's disconnection, once the link was unused for [`UNUSED`] or the phone has ended it.
async fn let_go(p: &mut Peer) -> Result<(), Error> {
    let until = p.now() + UNUSED;
    let mut unused = |p: &mut Peer| {
        p.lmp_take()?;
        // in our own turn: an answer still on its way would come in the place of the DISC's
        Ok(!p.awaiting && p.now() >= until)
    };
    match p.pump(&mut unused, UNUSED + secs(5.0)).await {
        // a phone that is gone by now has what it was given
        Ok(()) | Err(Error::Timeout(_)) => p.disconnect().await,
        Err(e) => Err(e),
    }
}

/// Pushes `data` to the phone's inbox as `name`, typed `mime` or by the name's extension, in packets no larger than
/// `obex_max` or the phone's limit. `timeout` bounds the discovery.
///
/// # Errors
///
/// [`Error::Timeout`] when no device answered the discovery, the phone did not answer SNRM or its IAS names no OBEX
/// server; [`Error::Refused`] when the phone refused the object; the air's.
pub async fn send(
    p: &mut Peer,
    data: &[u8],
    name: &str,
    mime: Option<&str>,
    timeout: Duration,
    obex_max: usize,
) -> Result<SendResult, Error> {
    let mut s = open(p, timeout).await?;
    let mut res = SendResult {
        sent: None,
        phone_nickname: s.phone_nickname.clone(),
    };
    let o = Object {
        mime: Some(mime.unwrap_or_else(|| obex::guess_type(name))),
        ..Object::file(name, data)
    };
    let (mut tp, client) = s.over(p);
    res.sent = Some(client.put(&mut tp, &o, obex_max, Progress::one(data.len())).await?);
    close(p, &mut s).await?;
    Ok(res)
}

/// PC Suite's folder browsing: connects to the phone's Folder Browsing service, goes down `path` (folder aliases),
/// makes and enters `make` when given, PUTs each of `objects` (name, bytes) in packets of at most `obex_max` bytes,
/// and closes. Progress counts all the objects' bytes. `timeout` bounds the discovery.
///
/// # Errors
///
/// [`Error::Refused`] when the phone refused a request; the session is still closed and files put before it stay.
/// Otherwise as [`send`].
pub async fn folder_put(
    p: &mut Peer,
    path: &[String],
    make: Option<&str>,
    objects: &[(String, Vec<u8>)],
    timeout: Duration,
    obex_max: usize,
) -> Result<FolderPutResult, Error> {
    let mut s = open_to(p, timeout, Some(&obex::FOLDER_BROWSING)).await?;
    let mut res = FolderPutResult {
        phone_nickname: s.phone_nickname.clone(),
        connection: s.client.connection,
        max_packet: s.client.max,
        ..FolderPutResult::default()
    };
    match folder_requests(p, &mut s, path, make, objects, obex_max, &mut res).await {
        Ok(()) => {
            close(p, &mut s).await?;
            Ok(res)
        }
        Err(e @ Error::Refused { .. }) => {
            // close anyway, so the phone is free for the next job
            let _ = close(p, &mut s).await;
            Err(e)
        }
        Err(e) => Err(e),
    }
}

/// [`folder_put`]'s requests on the open session.
async fn folder_requests(
    p: &mut Peer,
    s: &mut Session,
    path: &[String],
    make: Option<&str>,
    objects: &[(String, Vec<u8>)],
    obex_max: usize,
    res: &mut FolderPutResult,
) -> Result<(), Error> {
    let total: u64 = objects.iter().map(|(_, d)| d.len() as u64).sum();
    p.io().progress(0, total);
    let (mut tp, client) = s.over(p);
    for folder in path {
        client.enter(&mut tp, folder, false).await?;
        res.path.push(folder.clone());
    }
    if let Some(m) = make {
        let code = client.enter(&mut tp, m, true).await?;
        res.made = Some((String::from(m), code));
    }
    let mut before = 0u64;
    for (name, data) in objects {
        let progress = Progress { before, total };
        let sent = client
            .put(&mut tp, &Object::file(name, data), obex_max, progress)
            .await?;
        res.put.push(sent);
        before += data.len() as u64;
    }
    Ok(())
}

/// Opens an OBEX session with the phone and closes it, nothing put. `timeout` bounds the discovery.
///
/// # Errors
///
/// As [`send`].
pub async fn connect_obex(p: &mut Peer, timeout: Duration) -> Result<ObexConnection, Error> {
    let mut s = open(p, timeout).await?;
    close(p, &mut s).await?;
    Ok(ObexConnection {
        phone_nickname: s.phone_nickname,
        lsap: s.obex_lsap,
        response: s.client.response,
        max_packet: s.client.max,
    })
}

/// Whether the phone on the connected link `p` has a hardware version, asked over its own service; `None` where it has
/// no such service or does not say.
async fn has_version(p: &mut Peer) -> Result<Option<bool>, Error> {
    // its own end of the link, beside the ones of the IAS and of OBEX
    let mut own = match Stream::open(p, OUR_CLIENT_LSAP + 2, Framing::Phonet).await {
        Ok(own) => own,
        Err(Error::Timeout(_)) => return Ok(None),
        Err(e) => return Err(e),
    };
    let ask = &sync::ASK_VERSION;
    let mut m = vec![PHONET_MEDIUM, DEV_PHONE, DEV_PC, sync::PN_PHONE_INFO];
    m.extend_from_slice(&(ask.len() as u16).to_be_bytes());
    m.extend_from_slice(ask);
    own.send(p, &m)?;
    let until = p.now() + secs(5.0);
    let mut has = None;
    while has.is_none() && p.now() < until {
        // one message in a packet, as the phone takes them
        let (b, gone) = own.pump(p, until.saturating_sub(p.now())).await?;
        if b.get(3) == Some(&sync::PN_PHONE_INFO) {
            has = b.get(6..).and_then(sync::has_version);
        }
        if gone {
            break;
        }
    }
    own.close(p).await?;
    Ok(has)
}

/// Synchronises `stores` of `service` with the phone, once it has said that it has a hardware version where it is a
/// `versioned` one, which needs it. `timeout` bounds the discovery.
///
/// # Errors
///
/// As [`send`]; [`sync::run`]'s.
pub async fn synchronise(
    p: &mut Peer,
    service: Box<ngfxe_syncml::Service>,
    asked: (&[String], &ngfxe_syncml::Names),
    versioned: bool,
    timeout: Duration,
    obex_max: usize,
) -> Result<Synced, Error> {
    let found = link(p, timeout).await?;
    if versioned && has_version(p).await? == Some(false) {
        let_go(p).await?;
        return Ok(Synced::NoVersion);
    }
    let mut s = obex_to(p, found, Some(sync::TARGET)).await?;
    let client = s.client.clone();
    let done = sync::run(&mut s.over(p).0, client, service, asked, obex_max).await?;
    leave(p, &s).await?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::super::air::{run, station};
    use super::super::lap::Slots;
    use super::*;
    use crate::io::Task;

    /// The phone as the 6600 is: with its infrared on it finds the computer by itself, looks at its services and lets go;
    /// the person's file comes after.
    async fn phone(mut p: Peer, body: Vec<u8>) -> Result<SendResult, Error> {
        assert!(p.discover(secs(10.0), Slots::One).await?, "no computer");
        assert!(p.connect(secs(10.0)).await?, "no connection");
        assert_eq!(service(&mut p, &["mRouter"]).await?, None);
        p.disconnect().await?;
        // the 6600 looks again and again; this time it finds and doesn't connect
        assert!(p.discover(secs(10.0), Slots::One).await?, "not found again");
        p.sleep(secs(1.0)).await;
        send(&mut p, &body, "note.txt", None, secs(30.0), 65_535).await
    }

    async fn computer(mut p: Peer) -> Result<ReceiveResult, Error> {
        receive(&mut p, secs(120.0), &mut |name, _| Ok(String::from(name))).await
    }

    #[test]
    fn a_phone_that_only_looked_is_heard_again() {
        let ((a, pc), (b, ph)) = (station(1), station(2));
        let body: Vec<u8> = (0..5_000u32).map(|i| (i * 7 + i / 256) as u8).collect();
        let got = run(&a, Task::new(computer(pc)), &b, Task::new(phone(ph, body.clone())));
        let got = got.expect("the file");
        assert_eq!(got.received.len(), 1);
        assert_eq!(
            (got.received[0].name.as_str(), &got.received[0].body),
            ("note.txt", &body)
        );
    }

    /// The phone's side of a push: how long the link stayed after the computer closed its service.
    async fn stays(mut p: Peer) -> Result<Duration, Error> {
        assert!(p.answer(secs(30.0)).await?, "no connection");
        let (mut inbox, mut closed) = (Inbox::new(), None);
        p.pump(
            &mut |p: &mut Peer| {
                let mut on = |p: &mut Peer, what: Happened| -> Result<(), Error> {
                    if matches!(what, Happened::Disconnected) {
                        closed = Some(p.now());
                    }
                    Ok(())
                };
                answer_requests(p, &mut inbox, &mut on)?;
                Ok(!p.connected)
            },
            secs(60.0),
        )
        .await?;
        Ok(p.now() - closed.expect("the service was closed"))
    }

    #[test]
    fn the_link_stays_while_the_phone_opens_its_server_again() {
        let ((a, phone), (b, mut pc)) = (station(1), station(2));
        let push = async move { send(&mut pc, b"a note", "note.txt", None, secs(30.0), 65_535).await };
        let stayed = run(&a, Task::new(stays(phone)), &b, Task::new(push)).expect("the push");
        assert!(stayed >= UNUSED && stayed < UNUSED + secs(1.0), "{stayed:?}");
    }
}
