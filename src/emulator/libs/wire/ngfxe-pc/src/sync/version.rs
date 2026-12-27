// SPDX-License-Identifier: MPL-2.0

//! The hardware version a phone needs before it synchronises, and how it gets one. A phone gets it on the factory line,
//! and some phones here have none: their packages hold none. The phone's own version service, on the FBUS cable or on
//! its function on USB, says it and writes it: four characters, kept in the phone's permanent memory beside nothing else
//! \[C:run: the 5140's 3.17, the 6020's 05.22 and the 3220's 06.22 write one record of 18 bytes, and nothing more\].
//!
//! The synchronisation service asks for the version once, when the phone starts \[C:fw: the 5140's 3.17\], so a phone
//! that was given one has to start again before it synchronises. [`give`] switches it off, as its power key does; no
//! message that makes it start by itself is known \[C:run: message 05 with state 0E switches it off as well\].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

use serde::Serialize;

use crate::fbus::Error;
use crate::fbus::link::Link;

/// The phone's versions: `INFO_VERSION_READ_REQ` of PN_PHONE_INFO for the hardware's alone.
pub const PN_PHONE_INFO: u8 = 0x1B;
/// See [`PN_PHONE_INFO`]: the mask of the versions wanted, then a longer one that is empty \[C:fw: 05.50, 0x1601B4\].
pub const ASK_VERSION: [u8; 10] = [0x00, 0x01, 0x00, 0x07, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00];
/// The answer's message id to [`ASK_VERSION`].
const VERSION: u8 = 0x08;
/// `INFO_VERSION_WRITE_REQ` with one block, the hardware's of 12 octets: the text goes behind it, then four zeros.
const WRITE: [u8; 10] = [0x00, 0x01, 0x00, 0x09, 0x00, 0x01, 0x49, 0x0C, 0x00, 0x00];
/// The answer's message id to [`WRITE`].
const WRITTEN: u8 = 0x0A;
/// The phone's power service, PN_MTC, and the message that switches the phone off.
const PN_MTC: u8 = 0x15;
/// See [`PN_MTC`].
const OFF: [u8; 6] = [0x00, 0x01, 0x00, 0x05, 0x00, 0x00];
/// The answer's message id to [`OFF`].
const GOES_OFF: u8 = 0x68;
/// How long the phone may take for each answer.
pub const PATIENCE: Duration = Duration::from_secs(5);

/// The version for a phone whose board's own is in no document at hand: **assumed**, and no board's. The phone names it
/// to the PC in the description of itself, and synchronises with it as with any other \[C:run: the 5140, the 6020\].
pub const ASSUMED: &str = "0000";

/// What became of the version a phone was offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Given {
    /// The phone has one: nothing was written, and it stays on.
    Has,
    /// It is written, and the phone is switching itself off; it synchronises once it has started again.
    GoesOff,
}

/// Whether `answer`, the phone's to [`ASK_VERSION`], has a hardware version. `None`: it is another message.
#[must_use]
pub fn has_version(answer: &[u8]) -> Option<bool> {
    (answer.get(3) == Some(&VERSION)).then(|| {
        let status = answer.get(4) == Some(&0);
        // its block: the kind, its length, two octets more, the text
        status && answer.get(6) == Some(&0x49) && answer.get(10).is_some_and(|c| c.is_ascii_graphic())
    })
}

/// Asks the phone at the other end of `link`, for up to `timeout`, whether it has a hardware version.
///
/// # Errors
///
/// [`Error::NoAnswer`] where it says nothing.
pub async fn ask(link: &mut Link, timeout: Duration) -> Result<bool, Error> {
    let m = link
        .request_within(PN_PHONE_INFO, &ASK_VERSION, None, Some(&[VERSION]), timeout)
        .await?;
    Ok(has_version(&m.payload) == Some(true))
}

/// Gives the phone `version` where it has none, and then switches it off.
///
/// # Errors
///
/// [`Error::Malformed`] where `version` isn't four characters, which the phone takes alone, or where the phone refuses;
/// [`Error::NoAnswer`] where it says nothing.
pub async fn give(link: &mut Link, version: &str) -> Result<Given, Error> {
    let text = version.as_bytes();
    if text.len() != 4 || !text.iter().all(u8::is_ascii_graphic) {
        return Err(Error::Malformed(format!("{version:?} is no hardware version")));
    }
    if ask(link, PATIENCE).await? {
        return Ok(Given::Has);
    }
    let write: Vec<u8> = [&WRITE[..], text, &[0; 4]].concat();
    for (typ, payload, answer) in [(PN_PHONE_INFO, &write[..], WRITTEN), (PN_MTC, &OFF[..], GOES_OFF)] {
        let m = link
            .request_within(typ, payload, None, Some(&[answer]), PATIENCE)
            .await?;
        if m.payload.get(4) != Some(&0) {
            return Err(Error::Malformed(String::from("the phone refuses a hardware version")));
        }
    }
    Ok(Given::GoesOff)
}
