// SPDX-License-Identifier: MPL-2.0

//! The tools' sequences, request for request, on a socket: [`ngfxe_pc::fbus::seq`] driven over the link's wire and
//! the wall clock.
//!
//! Every timeout is in wall time: 3 s for each attempt of a model request while the phone may still be starting, 10 s
//! for a request, 1.5 s of silence after a bad checksum, 6 s for each refusal probe.

use std::time::Duration;

use ngfxe_pc::fbus::seq as pc;
pub use ngfxe_pc::fbus::seq::{
    AckTiming, AnswerTiming, BadChecksum, Conformance, Exchange, GammuIdentity, GnokiiIdentity, LongRequest, Refusal,
    SMS_FOLDER_LIST, Segmentation, SmsRead, WriteResult,
};

use super::decode::PhonebookEntry;
use super::{Error, Link, Memory};
use crate::wire::Wire;

/// gnokii's `nk6510.c`: `NK6510_Initialise()` asks GetModel until it is answered — each attempt a new link, 3 s each,
/// for up to `boot_timeout` — then `NK6510_Identify()` sends the IMEI and the version requests back to back.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone never answered GetModel, or left the IMEI or the version unanswered.
pub fn gnokii_identify<W: Wire>(link: &mut Link<W>, boot_timeout: Duration) -> Result<GnokiiIdentity, Error> {
    link.run(|l| Box::pin(pc::gnokii_identify(l, boot_timeout)))
}

/// Gammu's `identify`: the model and firmware by 0xD1 (`DCT3DCT4_GetModel`, each attempt a new Gammu run, 3 s each,
/// for up to `boot_timeout`); the subscription; PPM, hardware and IMEI by 0x1B, the original IMEI and the manufacture
/// month by 0x42, the product code by 0x1B; then `DCT4Info()`'s SIM-lock and UEM requests.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone never answered 0xD1, or left a request unanswered that Gammu cannot do without.
pub fn gammu_identify<W: Wire>(link: &mut Link<W>, boot_timeout: Duration) -> Result<GammuIdentity, Error> {
    link.run(|l| Box::pin(pc::gammu_identify(l, boot_timeout)))
}

/// gnokii's `--getphonebook MEMORY FIRST LAST`: each location's entry, or why there is none.
///
/// # Errors
///
/// [`Error::NoAnswer`] when a location went unanswered.
pub fn read_phonebook<W: Wire>(
    link: &mut Link<W>,
    memory: Memory,
    first: u16,
    last: u16,
) -> Result<Vec<PhonebookEntry>, Error> {
    link.run(|l| Box::pin(pc::read_phonebook(l, memory, first, last)))
}

/// `NK6510_WritePhonebookLocation()`: a name block, the caller group (none), one general number.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone did not answer; [`Error::Malformed`] for a name or number too long for its
/// block's length byte, or an answer too short to judge.
pub fn write_phonebook<W: Wire>(
    link: &mut Link<W>,
    memory: Memory,
    location: u16,
    name: &str,
    number: &str,
) -> Result<WriteResult, Error> {
    link.run(|l| Box::pin(pc::write_phonebook(l, memory, location, name, number)))
}

/// `gnokii --getsms IN`: the folder list, the Inbox's status in both memories, then each message's status and the
/// message.
///
/// # Errors
///
/// [`Error::NoAnswer`] when a request went unanswered (the phone does not answer the folder list while it is taking
/// a message in).
pub fn read_sms<W: Wire>(link: &mut Link<W>) -> Result<SmsRead, Error> {
    link.run(|l| Box::pin(pc::read_sms(l)))
}

/// FBUS Levels 0–1, as the PC sees them ([`ngfxe_pc::fbus::seq::conformance`]); the timings in wall milliseconds.
///
/// # Errors
///
/// [`Error::NoAnswer`] when `long` went unanswered.
pub fn conformance<W: Wire>(link: &mut Link<W>, long: Option<LongRequest>) -> Result<Conformance, Error> {
    link.run(|l| Box::pin(pc::conformance(l, long)))
}

/// The phone made ready for any tool, whatever the last one left behind ([`ngfxe_pc::fbus::seq::reset`]).
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone did not answer on the cable.
pub fn reset<W: Wire>(link: &mut Link<W>) -> Result<(), Error> {
    link.run(|l| Box::pin(pc::reset(l)))
}

/// Sends one message of type `typ` and waits for the phone's message of the same type.
///
/// # Errors
///
/// [`Error::NoAnswer`] when none came.
pub fn exchange<W: Wire>(link: &mut Link<W>, typ: u8, payload: &[u8]) -> Result<Exchange, Error> {
    link.run(|l| Box::pin(pc::exchange(l, typ, payload)))
}
