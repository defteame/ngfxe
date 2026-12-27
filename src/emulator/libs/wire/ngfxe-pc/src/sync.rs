// SPDX-License-Identifier: MPL-2.0

//! A phone's contacts and calendar kept the same as the PC's: SyncML 1.1 over OBEX, whatever link carries it. The PC
//! is the server (`ngfxe_syncml`) and the phone the client, though the PC begins: it PUTs what it asks for and GETs the
//! phone's message, then PUTs its answer to that and GETs the next, until the session is over
//! \[C:doc: the SyncML OBEX binding 1.1; C:run: a 6230 with 05.50\].
//!
//! **What the phone needs** \[C:run: 05.50\]. Its clock is set, and it is at its start screen: else it refuses the
//! first message ([`Synced::NotNow`]). It has a hardware version, too: one without it takes the message, then stops
//! and starts again. So the phone is asked for its version first ([`has_version`]), and without one nothing is begun
//! ([`Synced::NoVersion`]); [`version::give`] gives it one.

use alloc::boxed::Box;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use ngfxe_syncml::{Names, Service, Stage, Store, TYPE_WBXML};
use serde::Serialize;

use crate::error::Error;
use crate::files;
use crate::obex::client::{Carrier, Client, Object, Progress};

pub mod version;

pub use version::{ASK_VERSION, PN_PHONE_INFO, has_version};

/// The Target of a phone's synchronisation service as a client's \[C:doc: the SyncML OBEX binding 1.1\].
pub const TARGET: &[u8] = b"SYNCML-SYNC";
/// A phone's synchronisation service as a client in its Bluetooth records \[C:doc: the SyncML Bluetooth binding\].
const CLIENT: [u8; 16] = [
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x02, 0xEE, 0x00, 0x00, 0x02,
];
/// The most messages of the phone's in one session: a full store, one entry in each \[S\].
const MESSAGES_MAX: usize = ngfxe_syncml::STORES * ngfxe_syncml::ITEMS_MAX + 100;
/// Forbidden: the phone takes no synchronisation now.
const FORBIDDEN: u8 = 0xC3;
/// How often the first message is offered, a [`PAUSE`] between: the note a phone shows about its new cable is over by
/// then, but a session it has refused once stays refused, so each offer has its own \[C:run: 05.50, three seconds\].
const OFFERS: usize = 8;
/// See [`OFFERS`].
const PAUSE: Duration = Duration::from_secs(1);

/// The phone's service, by its UUID and its Target.
#[must_use]
pub fn service() -> files::Service {
    files::Service::Other {
        uuid: CLIENT,
        target: TARGET.to_vec(),
    }
}

/// How a synchronisation ended.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub enum Synced {
    /// It is over: the PC's stores as they are now, and what was done ([`Service::take_told`]).
    Done(#[serde(skip)] Box<Service>),
    /// The phone has no hardware version, and would start again in the middle: nothing was begun. [`version::give`]
    /// cures it.
    NoVersion,
    /// The phone does not synchronise now: its clock is not set, or it is not at its start screen. The result of the
    /// last synchronisation stands there until it is acknowledged \[C:run: a 6230's "Contacts: OK"\].
    NotNow,
    /// The phone left it before it was over: the PC's stores are as the last [`Standing`] has them.
    Ended,
}

/// The PC's stores in the middle of a synchronisation, with what the phone has said so far and what is about to go to
/// it: they go out before each answer of the PC's, so that a job that breaks off or is stopped loses nothing
/// ([`Service::left`]). A phone does not say again what it has reported once, and an entry that was on its way may have
/// come to it.
#[derive(Clone, PartialEq, Eq)]
pub struct Standing(pub Box<Service>);

/// How many entries each store has.
fn held(service: &Service) -> [usize; ngfxe_syncml::STORES] {
    let held = |s: &Store| s.entries.iter().filter(|e| !e.gone).count();
    service.stores.each_ref().map(held)
}

impl fmt::Debug for Standing {
    /// Counts alone, as [`Synced`]'s.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let entries = self.0.stores.iter().flat_map(|s| &s.entries);
        f.debug_struct("Standing")
            .field("entries", &held(&self.0))
            .field("on_the_way", &entries.filter(|e| e.sent).count())
            .finish()
    }
}

impl fmt::Debug for Synced {
    /// What was done and how many entries each store has, never what they say: the jobs' outcomes go to the phone's log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Synced::Done(service) => f
                .debug_struct("Done")
                .field("told", &service.told)
                .field("entries", &held(service))
                .finish(),
            Synced::NoVersion => f.write_str("NoVersion"),
            Synced::NotNow => f.write_str("NotNow"),
            Synced::Ended => f.write_str("Ended"),
        }
    }
}

/// Synchronises `stores` of `service`, which begins under `names`, from the open session `client` on, and closes it: OBEX
/// packets of at most `obex_max` bytes.
///
/// # Errors
///
/// The carrier's; an OBEX server that is another service's; a message that is no SyncML; a phone that never comes to an
/// end. After one of them the PC's stores are as after [`Synced::Ended`].
pub async fn run<C: Carrier>(
    c: &mut C,
    mut client: Client,
    mut service: Box<Service>,
    (stores, names): (&[String], &Names),
    obex_max: usize,
) -> Result<Synced, Error> {
    if client.connection.is_none() {
        // the inbox takes any CONNECT, and gives it no number
        client.disconnect(c).await?;
        return Err(Error::Protocol(String::from(
            "the phone does not synchronise over this link",
        )));
    }
    let session = service
        .session
        .id
        .parse::<u16>()
        .unwrap_or(0)
        .wrapping_add(1)
        .max(1)
        .to_string();
    let stores: Vec<&str> = stores.iter().map(String::as_str).collect();
    let Some(first) = service.notify_as(names, &session, &stores) else {
        client.disconnect(c).await?;
        return Ok(Synced::Done(service));
    };
    let mut offers = 1;
    while !put(c, &client, &first, obex_max).await? {
        client.disconnect(c).await?;
        if offers == OFFERS {
            return Ok(Synced::NotNow);
        }
        offers += 1;
        let then = c.io().now() + PAUSE;
        c.io().until(then).await;
        client = Client::connect(c, Some(TARGET), u16::try_from(obex_max).unwrap_or(u16::MAX)).await?;
    }
    for _ in 0..MESSAGES_MAX {
        let Some(theirs) = given(client.get_type(c, TYPE_WBXML).await)? else {
            client.disconnect(c).await?;
            return Ok(Synced::Ended);
        };
        let ours = service
            .answer(&theirs)
            .map_err(|_| Error::Protocol(String::from("the phone's message is no SyncML")))?;
        c.io().stand(Standing(service.clone()));
        let taken = given(put(c, &client, &ours, obex_max).await)? == Some(true);
        let done = match service.session.stage {
            Stage::Over => Synced::Done(service),
            Stage::Alerts | Stage::Changes | Stage::Results if taken => continue,
            _ => Synced::Ended,
        };
        client.disconnect(c).await?;
        return Ok(done);
    }
    Err(Error::Protocol(String::from(
        "the phone never came to the end of the synchronisation",
    )))
}

/// What the phone gave in the middle of a session; `None`: it refused, as it does once it has left the session.
fn given<T>(r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Err(Error::Refused { .. }) => Ok(None),
        r => r.map(Some),
    }
}

/// PUTs `message`; `false`: the phone takes none now.
async fn put<C: Carrier>(c: &mut C, client: &Client, message: &[u8], obex_max: usize) -> Result<bool, Error> {
    let o = Object {
        name: None,
        mime: Some(TYPE_WBXML),
        description: None,
        time: None,
        data: message,
    };
    match client.put(c, &o, obex_max, Progress::one(message.len())).await {
        Err(Error::Refused { code: FORBIDDEN, .. }) => Ok(false),
        r => r.map(|_| true),
    }
}

#[cfg(test)]
mod tests;
