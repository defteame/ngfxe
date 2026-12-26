// SPDX-License-Identifier: MPL-2.0

//! The operator's multimedia messages, as plain data: those the host gives the network's MMSC for the phone, and those
//! the phone sent through it. The MMSC keeps and forwards them (`ngfxe-ipnet`'s `mms`); the assembly that owns the
//! network passes them to and from the host (`ngfxe-assembly`'s `World`), and the session carries them in its protocol.
//! The operator's mail service (`ngfxe-ipnet`'s `mail`) hands its mails over in the same form.

use alloc::string::String;
use alloc::vec::Vec;

/// One part of a message: a picture, a text, a sound, the presentation.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct MmsPart {
    /// Its media type, with its `charset` where it names one (`text/plain; charset=utf-8`, `image/jpeg`).
    pub content_type: String,
    /// Its name (`photo.jpg`; empty: the MMSC names it).
    pub name: String,
    /// Its octets.
    pub data: Vec<u8>,
}

/// A message.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct MmsMessage {
    /// The MMSC's number for it (0 for one the host gives: the MMSC numbers it).
    pub id: u32,
    /// Who it is from: a number or an e-mail address (empty for a multimedia message the phone sent).
    pub from: String,
    /// Its recipients, as the phone addressed them (none for one the host gives: the phone).
    pub to: Vec<String>,
    /// Its subject.
    pub subject: String,
    /// Its parts, in order.
    pub parts: Vec<MmsPart>,
}

/// A message for the phone that the phone would not take, as the phone itself told the MMSC.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MmsRefused {
    /// The MMSC's number for it.
    pub id: u32,
    /// Its parts' octets.
    pub octets: u32,
    /// The phone did not know what it was asked to fetch, where it otherwise rejected the message.
    pub unknown: bool,
}
