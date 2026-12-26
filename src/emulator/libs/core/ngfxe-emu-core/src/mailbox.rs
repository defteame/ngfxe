// SPDX-License-Identifier: MPL-2.0

//! The phone's mailbox at the operator's mail service, as plain data between the network and a host that keeps it from
//! one start of the phone to the next. The service holds it (`ngfxe-ipnet`'s `mail`); the assembly that owns the
//! network passes it to and from the host (`ngfxe-assembly`'s `World`), and the session carries it in its protocol.

use alloc::vec::Vec;

/// A mail in the mailbox.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct KeptMail {
    /// Its number, never given twice.
    pub number: u32,
    /// Its flags, as the service has them (`ngfxe-ipnet`'s `mail::flag`).
    pub flags: u8,
    /// When it came, seconds since 1970-01-01 by the network's clock.
    pub date: u64,
    /// The message (RFC 5322); `None` for one the host was told before.
    pub message: Option<Vec<u8>>,
}

/// The mailbox.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Mailbox {
    /// The next mail's number.
    pub next: u32,
    /// The mails, oldest first.
    pub mails: Vec<KeptMail>,
}
