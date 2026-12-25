// SPDX-License-Identifier: MPL-2.0

//! What a PC's job does over the USB cable: find the phone, and use one of its services.
//!
//! A phone has its OBEX functions one beside the other, all alike by their descriptors: which one gives a service is
//! learnt by asking each for it.

use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use super::descriptor::{Function, OBEX};
use super::host::{Host, Phone};
use super::pipe::Pair;
use crate::error::Error;
use crate::files::{FileAnswer, FileStep, Service};
use crate::io::Io;
use crate::obex::client::{Client, OnLine};
use crate::obex::files::{run, target};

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

/// Opens an OBEX session for `service` on the first of `phone`'s functions that takes it, with packets of up to `max`
/// bytes.
async fn obex(host: Host, phone: &Phone, service: &Service, max: u16) -> Result<(Pair, Function, Client), Error> {
    let mut host = host;
    let mut why = Error::Protocol(String::from("the phone has no OBEX on its USB"));
    for f in phone.configuration.functions(OBEX) {
        let mut pair = Pair::open(host, phone, &f).await?;
        match Client::connect(&mut OnLine::new(&mut pair), target(service), max).await {
            Ok(client) => return Ok((pair, f, client)),
            // this one is for something else, or for nobody
            Err(e @ (Error::Refused { .. } | Error::Timeout(_) | Error::Protocol(_))) => why = e,
            Err(e) => return Err(e),
        }
        host = pair.close(phone, &f).await?;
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
    let (mut pair, function, client) = obex(host, &phone, service, max).await?;
    let mut line = OnLine::new(&mut pair);
    let done = run(&mut line, &client, service, steps, obex_max).await?;
    // the phone writes a file out when the session ends
    client.disconnect(&mut line).await?;
    pair.close(&phone, &function).await?;
    Ok(done)
}
