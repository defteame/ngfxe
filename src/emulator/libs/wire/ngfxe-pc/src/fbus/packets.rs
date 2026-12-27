// SPDX-License-Identifier: MPL-2.0

//! Phonet messages over the phone's own function on USB ([`PHONET`]): the services that the FBUS cable leads to, without
//! FBUS. A message is one transfer: six bytes of head and the payload. It is not split, numbered, summed or
//! acknowledged, since the bus does that. \[C:run: a 6230 with 05.50 answers the version request so sent, and gives its
//! own messages the same head.\]
//!
//! | Byte | |
//! |---|---|
//! | 0 | [`MEDIUM`] |
//! | 1, 2 | the receiver's device, the sender's ([`DEV_PHONE`], [`DEV_PC_PHONET`]) |
//! | 3 | the message's type: the resource |
//! | 4, 5 | the payload's length, the high byte first |

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_phonet::fbus::{DEV_PC_PHONET, DEV_PHONE};

use crate::error::Error;
use crate::io::{Io, Line as _, Waiting};
use crate::usb::descriptor::{Function, PHONET};
use crate::usb::host::{Host, Phone};
use crate::usb::pipe::Pair;
use crate::usb::session::connect;

/// The first byte of a message on USB, as FBUS has its frame id \[C:fw: the 6230's number for the link; C:run\].
pub const MEDIUM: u8 = 0x1B;
/// A message's head.
const HEAD: usize = 6;

/// The message `payload` of type `typ` for the phone; its length has two bytes, so what is over them is left out.
#[must_use]
pub fn message(typ: u8, payload: &[u8]) -> Vec<u8> {
    let payload = &payload[..payload.len().min(usize::from(u16::MAX))];
    let [high, low] = (payload.len() as u16).to_be_bytes();
    let mut b = Vec::with_capacity(HEAD + payload.len());
    b.extend([MEDIUM, DEV_PHONE, DEV_PC_PHONET, typ, high, low]);
    b.extend_from_slice(payload);
    b
}

/// Takes the first whole message off `b`: its type and payload. What cannot begin one is dropped.
fn first(b: &mut Vec<u8>) -> Option<(u8, Vec<u8>)> {
    let junk = b.iter().position(|&x| x == MEDIUM).unwrap_or(b.len());
    b.drain(..junk);
    let len = usize::from(u16::from_be_bytes([*b.get(4)?, *b.get(5)?]));
    let typ = b[3];
    (b.len() >= HEAD + len).then(|| {
        let m = b[HEAD..HEAD + len].to_vec();
        b.drain(..HEAD + len);
        (typ, m)
    })
}

/// The function, open.
#[derive(Debug)]
pub struct Packets {
    pair: Pair,
    phone: Phone,
    function: Function,
    /// What came and is not a whole message yet.
    part: Vec<u8>,
}

impl Packets {
    /// Opens the function of the phone on the cable, looked for up to `timeout`.
    ///
    /// # Errors
    ///
    /// No phone came, or it has no such function; it went.
    pub fn open(io: &Io, timeout: Duration) -> Waiting<'_, Result<Packets, Error>> {
        Box::pin(async move {
            let (host, phone) = connect(io, timeout).await?;
            Packets::on(host, phone).await
        })
    }

    /// Opens the function of `phone`, found on the PC's port `host`.
    ///
    /// # Errors
    ///
    /// The phone has no such function; it went.
    pub async fn on(host: Host, phone: Phone) -> Result<Packets, Error> {
        let function = phone.configuration.functions(PHONET).next();
        let function =
            function.ok_or_else(|| Error::Protocol(String::from("the phone has no service of its own on its USB")))?;
        Ok(Packets {
            pair: Pair::open(host, &phone, &function).await?.of_messages(),
            phone,
            function,
            part: Vec::new(),
        })
    }

    /// Sends a message.
    ///
    /// # Errors
    ///
    /// The phone went.
    pub fn send(&mut self, typ: u8, payload: &[u8]) -> Result<(), Error> {
        self.pair.send(&message(typ, payload))
    }

    /// The phone's next message, its type and payload; `None` when none came by `until`.
    ///
    /// # Errors
    ///
    /// The phone went.
    pub async fn receive(&mut self, until: Duration) -> Result<Option<(u8, Vec<u8>)>, Error> {
        loop {
            if let Some(m) = first(&mut self.part) {
                return Ok(Some(m));
            }
            let b = self.pair.receive(until).await?;
            if b.is_empty() {
                return Ok(None);
            }
            self.part.extend(b);
        }
    }

    /// Closes the function, and gives the PC's port back.
    ///
    /// # Errors
    ///
    /// The phone refused, or went.
    pub async fn close(self) -> Result<Host, Error> {
        self.pair.close(&self.phone, &self.function).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_written_with_its_head() {
        assert_eq!(
            message(0x1B, &[0x00, 0x01, 0x00, 0x07, 0x01, 0x00]),
            [0x1B, 0x00, 0x10, 0x1B, 0x00, 0x06, 0x00, 0x01, 0x00, 0x07, 0x01, 0x00]
        );
        assert_eq!(message(0x6D, &[7; 300])[..HEAD], [0x1B, 0x00, 0x10, 0x6D, 0x01, 0x2C]);
    }

    /// In pieces, two at once and behind bytes that begin none.
    #[test]
    fn messages_are_read_whole() {
        let mut b = alloc::vec![0x00, 0x1B, 0x10, 0x00, 0x1B];
        assert_eq!(first(&mut b), None);
        b.extend([0x00, 0x02, 0xAA]);
        assert_eq!(first(&mut b), None);
        b.extend([0xBB, 0x1B, 0x10, 0x00, 0x0A, 0x00, 0x00]);
        assert_eq!(first(&mut b), Some((0x1B, alloc::vec![0xAA, 0xBB])));
        assert_eq!(first(&mut b), Some((0x0A, Vec::new())));
        assert_eq!((first(&mut b), b.len()), (None, 0));
    }
}
