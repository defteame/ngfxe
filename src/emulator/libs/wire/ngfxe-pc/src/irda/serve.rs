// SPDX-License-Identifier: MPL-2.0

//! A PC that offers a service over infrared and waits for the phone to call it.
//!
//! The 6600 looks for a computer by itself while its infrared is on (5.53.0 \[C:fw\]): it discovers, takes the first
//! device whose hints say "computer", connects IrLAP, asks the IAS for the class [`MROUTER`] and connects Tiny TP to
//! the LSAP it names. A PC without that class is let go. The bytes in the Tiny TP packets are then the line itself,
//! without IrCOMM's control octet.
//!
//! [`serve`] answers until a phone has connected to the service; the [`Served`] line holds the link from there. The
//! phone is the primary: it polls, and what this side has to say goes with the answer.

use alloc::format;
use alloc::vec::Vec;
use core::time::Duration;

use super::lmp::SERVICE_LSAP;
use super::{Error, Event, Peer};
use crate::error::{repr, timed_out};
use crate::io::{Io, Line, secs};

/// The IAS class a Symbian phone's connection to a PC looks for.
pub const MROUTER: &str = "mRouter";

/// The most octets of the line in one Tiny TP packet. The phone says that it takes 2,048, and its serial port over
/// infrared lets go of the link when they come longer than some five hundred, or many of them at once \[C:run: 480 is
/// too long, 384 and 256 are not\].
const PIECE: usize = 256;

/// How long the line is ours before an answer goes: the phone's transceiver turns round in it.
const TURNAROUND: Duration = Duration::from_millis(5);

/// How long a phone that closed the service has to end the link.
const GOODBYE: Duration = Duration::from_secs(2);

/// A line to a phone that connected to our service.
#[derive(Debug)]
pub struct Served {
    p: Peer,
    /// The phone polled us and waits for the answer.
    owed: bool,
}

/// Offers the service `class` on `p` until a phone has connected to it.
///
/// # Errors
/// [`Error::Timeout`] when none has in `timeout`: the message says how far one came. The air's.
pub async fn serve(mut p: Peer, class: &'static str, timeout: Duration) -> Result<Served, Error> {
    let deadline = p.now() + timeout;
    p.offer(class);
    p.log_info(&format!(
        "offering {} to a phone that looks for a computer",
        repr(class)
    ));
    let mut came = None;
    while p.answer(deadline.saturating_sub(p.now())).await? {
        came = Some("the phone connected and did not ask for the service");
        let line = format!("IrLAP connected to {}", repr(&p.phone_nickname()));
        p.log_info(&line);
        let mut owed = false;
        while p.connected {
            p.lmp_take()?;
            if p.events.contains(&Event::Connected(SERVICE_LSAP)) {
                p.events.retain(|e| *e != Event::Connected(SERVICE_LSAP));
                return Ok(Served { p, owed });
            }
            if core::mem::take(&mut owed) {
                p.sleep(TURNAROUND).await;
                p.turn();
            }
            let left = deadline.saturating_sub(p.now());
            match p.air_recv(left).await? {
                Some(f) => owed = p.handle(&f) && p.connected,
                None => p.connected = false, // the time is over
            }
        }
        p.log_info("the phone let go of the link");
    }
    Err(timed_out(came.unwrap_or(if p.daddr == 0 {
        "the phone never looked for a device (is its infrared on?)"
    } else {
        "the phone found this PC and did not connect"
    })))
}

impl Served {
    /// The station, for what it knows of the phone.
    #[must_use]
    pub fn peer(&self) -> &Peer {
        &self.p
    }

    /// The bytes the phone sent on the service.
    fn taken(&mut self) -> Vec<u8> {
        let mut got = Vec::new();
        for e in core::mem::take(&mut self.p.events) {
            if let Event::Data(SERVICE_LSAP, d) = e {
                got.extend_from_slice(&d);
            }
        }
        got
    }

    /// Whether the phone, or its link, has let go of the service.
    fn gone(&self) -> bool {
        !self.p.connected || self.p.conn(SERVICE_LSAP).is_none()
    }

    /// Answers the phone's polls until it has let go of the link too, so that it ends it as it would with any computer.
    async fn let_go(&mut self) -> Result<(), Error> {
        let until = self.p.now() + GOODBYE;
        while self.p.connected && self.p.now() < until {
            if core::mem::take(&mut self.owed) {
                self.p.sleep(TURNAROUND).await;
                self.p.turn();
            }
            if let Some(f) = self.p.air_recv(until - self.p.now()).await? {
                self.owed = self.p.handle(&f) && self.p.connected;
                self.p.lmp_take()?;
            }
        }
        self.p.connected = false;
        Ok(())
    }
}

impl Line for Served {
    fn io(&self) -> &Io {
        self.p.io()
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.gone() {
            return Err(Error::Closed);
        }
        bytes
            .chunks(PIECE)
            .try_for_each(|piece| self.p.ttp_send(SERVICE_LSAP, piece))
    }

    async fn receive(&mut self, until: Duration) -> Result<Vec<u8>, Error> {
        loop {
            self.p.lmp_take()?;
            let got = self.taken();
            if !got.is_empty() {
                return Ok(got); // the answer to the poll waits for what these bytes bring about
            }
            if self.gone() {
                self.let_go().await?;
                return Err(Error::Closed);
            }
            if core::mem::take(&mut self.owed) {
                self.p.sleep(TURNAROUND).await;
                self.p.turn();
            }
            let now = self.p.now();
            if now >= until {
                return Ok(Vec::new());
            }
            let wait = (until - now).min(secs(1.0));
            if let Some(f) = self.p.air_recv(wait).await? {
                self.owed = self.p.handle(&f) && self.p.connected;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::air::{run, station};
    use super::super::lap::Slots;
    use super::super::lmp::{LM_CONNECT, LM_DISC, TTP_CONNECT};
    use super::super::session::service;
    use super::*;
    use crate::io::Task;

    /// The phone's LSAP in these tests.
    const PHONE: u8 = 0x12;

    /// The phone's way to the service `class`: discovery, IrLAP, the IAS, and where the PC `has` it Tiny TP and some
    /// words each way; the end.
    async fn call(mut p: Peer, class: &'static str, has: bool) -> Result<(), Error> {
        assert!(p.discover(secs(10.0), Slots::Six).await?, "the PC is found");
        assert_eq!(p.peer_info[0] & 6, 4, "a computer, and no PDA");
        assert!(p.connect(secs(10.0)).await?, "it takes the connection");
        let at = service(&mut p, &[class]).await?;
        assert_eq!(at.is_some(), has);
        let Some(at) = at else {
            return p.disconnect().await;
        };
        p.new_conn(PHONE, at, true).recv_credit = 14;
        p.send_ctrl(at, PHONE, LM_CONNECT, 0, &TTP_CONNECT);
        p.pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                Ok(p.conn(PHONE).is_some_and(|c| c.up))
            },
            secs(10.0),
        )
        .await?;
        p.ttp_send(PHONE, &[0x55; 5_000])?;
        let mut got = Vec::new();
        p.pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                for e in core::mem::take(&mut p.events) {
                    if let Event::Data(PHONE, d) = e {
                        assert!(d.len() <= PIECE);
                        got.extend(d);
                    }
                }
                Ok(got.len() >= 3_000)
            },
            secs(30.0),
        )
        .await?;
        assert_eq!(got, [0xAA; 3_000]);
        p.send_ctrl(at, PHONE, LM_DISC, 0x01, &[]);
        p.pump(
            &mut |p: &mut Peer| {
                p.lmp_take()?;
                Ok(p.tx_idle())
            },
            secs(5.0),
        )
        .await?;
        p.disconnect().await
    }

    #[test]
    fn a_phone_finds_the_service_and_bytes_cross_both_ways() {
        let ((a, pc), (b, phone)) = (station(1), station(2));
        let pc = Task::new(async move {
            let mut line = serve(pc, MROUTER, secs(60.0)).await?;
            let mut got = 0;
            while got < 5_000 {
                got += line.receive(secs(60.0)).await?.len();
            }
            line.send(&[0xAA; 3_000])?;
            // a time that has come is no end
            let soon = line.io().now() + Duration::from_millis(1);
            assert!(line.receive(soon).await?.is_empty());
            let end = loop {
                match line.receive(secs(120.0)).await {
                    Ok(b) => assert!(b.is_empty(), "nothing more comes"),
                    Err(e) => break e,
                }
            };
            Ok::<_, Error>((got, end, line.send(b"late").is_err()))
        });
        let got = run(&a, pc, &b, Task::new(call(phone, MROUTER, true)));
        assert_eq!(got.expect("served"), (5_000, Error::Closed, true));
    }

    #[test]
    fn a_phone_that_wants_another_service_is_told_there_is_none_and_the_wait_goes_on() {
        let ((a, pc), (b, phone)) = (station(1), station(2));
        let pc = Task::new(async move { serve(pc, MROUTER, secs(40.0)).await.map(|_| ()) });
        let got = run(&a, pc, &b, Task::new(call(phone, "IrDA:IrCOMM", false)));
        let e = got.expect_err("no phone took the service");
        assert_eq!(
            alloc::string::ToString::to_string(&e),
            "the phone connected and did not ask for the service"
        );
    }
}
