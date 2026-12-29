// SPDX-License-Identifier: MPL-2.0

//! What a PC's job does over the USB cable: find the phone, and use one of its services.
//!
//! A phone has its OBEX functions one beside the other, all alike by their descriptors but for the text that names each.
//! The one of the service's name is asked for it first, then each of the others, as one without texts can only be. The
//! order matters: a 9500's first function, "SYNCML-SYNC-CLIENT-INIT", takes a CONNECT to another service and never says a
//! word \[C:run: 05.22(07)\].

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use super::descriptor::{Function, OBEX, PHONET};
use super::host::{Host, Phone};
use super::pipe::Pair;
use crate::error::{Error, timed_out};
use crate::fbus::packets::Packets;
use crate::files::{FileAnswer, FileStep, Service};
use crate::io::{Io, secs};
use crate::obex::client::{ANSWER, Client, OnLine};
use crate::obex::files::{run, target};
use crate::sync::{self, Synced};

/// The phone on the cable, looked for up to `timeout`.
///
/// # Errors
///
/// No phone came, or it could not be set up.
pub async fn connect(io: &Io, timeout: Duration) -> Result<(Host, Phone), Error> {
    let mut host = Host::new(io.clone());
    let phone = host.phone(io.now() + timeout).await?;
    Ok((host, phone))
}

/// What a phone calls the function that gives `service` \[C:run: the 9500's 05.22(07) and the 7710's 4.10.0\]. That of
/// synchronisation has its Target for a name.
fn text(service: &Service) -> Option<&str> {
    match service {
        Service::PcSuite | Service::FileTransfer => Some("PC Suite Services"),
        Service::ObjectPush | Service::MRouter => None,
        Service::Other { target, .. } => core::str::from_utf8(target).ok(),
    }
}

/// How long a function may take over its CONNECT, in seconds, each time it is opened. A phone at work can lose the one
/// that comes as its program starts over after the last session; with the function opened anew it hears the next one, and
/// it answers one it has heard within a second \[C:run: the 7710's 4.10.0\].
const CONNECTS: [f64; 3] = [5.0, 15.0, ANSWER];

/// Opens an OBEX session for `service` on the first of `phone`'s functions that takes it, the one named for it before the
/// others, with packets of up to `max` bytes.
async fn obex(host: Host, phone: &Phone, service: &Service, max: u16) -> Result<(Pair, Function, Client), Error> {
    let mut host = host;
    let mut why = Error::Protocol(String::from("the phone has no OBEX on its USB"));
    let mut functions: Vec<_> = phone.configuration.functions(OBEX).collect();
    if let Some(wanted) = text(service)
        && functions.len() > 1
    {
        for k in 0..functions.len() {
            if host.name(phone, &functions[k]).await.as_deref() == Some(wanted) {
                functions[..=k].rotate_right(1);
                break;
            }
        }
    }
    for f in functions {
        for patience in CONNECTS {
            let mut pair = Pair::open(host, phone, &f).await?.of_messages();
            let mut line = OnLine::new(&mut pair).patient(patience);
            match Client::connect(&mut line, target(service), max).await {
                Ok(client) => return Ok((pair, f, client)),
                // this one is for something else, or for nobody
                Err(e @ (Error::Refused { .. } | Error::Timeout(_) | Error::Protocol(_))) => why = e,
                Err(e) => return Err(e),
            }
            host = pair.close(phone, &f).await?;
            if !matches!(why, Error::Timeout(_)) {
                break;
            }
        }
    }
    Err(why)
}

/// Does `steps` with the phone's `service` in one session, the phone looked for up to `timeout`.
///
/// # Errors
///
/// The phone is not there, has no such service, or went on the way.
pub async fn files(
    io: &Io,
    service: &Service,
    steps: &[FileStep],
    timeout: Duration,
    obex_max: usize,
) -> Result<Vec<FileAnswer>, Error> {
    let (host, phone) = connect(io, timeout).await?;
    let max = u16::try_from(obex_max).unwrap_or(u16::MAX);
    let (mut pair, function, client) = Box::pin(obex(host, &phone, service, max)).await?;
    let mut line = OnLine::new(&mut pair);
    let done = run(&mut line, &client, service, steps, obex_max).await?;
    // the phone writes a file out when the session ends
    client.disconnect(&mut line).await?;
    pair.close(&phone, &function).await?;
    Ok(done)
}

/// The phone, looked for up to `timeout`, once it has said over its own function that it has a hardware version;
/// `None`: it has none. One without that function on its cable has nothing to say it with, and isn't asked.
async fn with_version(io: &Io, timeout: Duration) -> Result<Option<(Host, Phone)>, Error> {
    let (host, phone) = connect(io, timeout).await?;
    if phone.configuration.functions(PHONET).next().is_none() {
        return Ok(Some((host, phone)));
    }
    let until = io.now() + secs(5.0);
    let mut own = Packets::on(host, phone.clone()).await?;
    own.send(sync::PN_PHONE_INFO, &sync::ASK_VERSION)?;
    let has = loop {
        match own.receive(until).await? {
            Some((sync::PN_PHONE_INFO, m)) => {
                if let Some(has) = sync::has_version(&m) {
                    break has;
                }
            }
            Some(_) => {}
            None => return Err(timed_out("the phone did not say its version")),
        }
    };
    let host = own.close().await?;
    Ok(has.then_some((host, phone)))
}

/// Synchronises `stores` of `service` with the phone, looked for up to `timeout`, once it has said that it has a
/// hardware version, where it is a `versioned` one, which needs it, and can be asked.
///
/// # Errors
///
/// The phone is not there, has no such service, or went on the way; [`sync::run`]'s.
pub async fn synchronise(
    io: &Io,
    service: Box<ngfxe_syncml::Service>,
    asked: (&[String], &ngfxe_syncml::Names),
    versioned: bool,
    timeout: Duration,
    obex_max: usize,
) -> Result<Synced, Error> {
    let found = if versioned {
        with_version(io, timeout).await?
    } else {
        Some(connect(io, timeout).await?)
    };
    match found {
        Some((host, phone)) => synchronise_with(host, &phone, service, asked, obex_max).await,
        None => Ok(Synced::NoVersion),
    }
}

/// [`synchronise`] with `phone`, which has a hardware version, needs none, or has no function to say so.
async fn synchronise_with(
    host: Host,
    phone: &Phone,
    service: Box<ngfxe_syncml::Service>,
    asked: (&[String], &ngfxe_syncml::Names),
    obex_max: usize,
) -> Result<Synced, Error> {
    let max = u16::try_from(obex_max).unwrap_or(u16::MAX);
    let (mut pair, function, client) = Box::pin(obex(host, phone, &sync::service(), max)).await?;
    let mut line = OnLine::new(&mut pair);
    let done = sync::run(&mut line, client, service, asked, obex_max).await?;
    pair.close(phone, &function).await?;
    Ok(done)
}
