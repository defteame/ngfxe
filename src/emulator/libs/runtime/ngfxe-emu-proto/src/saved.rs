// SPDX-License-Identifier: MPL-2.0

//! The replay log's magic, formats, writer and reader, re-exported at the crate's root (the crate's docs, "On disk").
//! `wire6` holds format 10's header and its options' format 6; `cell` holds the cell's options as format 6's fields
//! hold them.

mod cell;
mod wire6;

use alloc::vec::Vec;

pub(crate) use cell::{CellWire, InternetWire};

use crate::ProtoError;
use crate::api::{BlobKind, ReplayHeader, ReplayRecord};
use crate::options::SessionOptions;
// what the formats' docs link to
#[cfg(doc)]
use crate::{api::Command, api::ReplayEntry, common::PlugAt, payload};

/// The options' format inside a replay log's header: 6 in log format 10 (`wire6`), 7 in 11 and later. Bump it with
/// [`REPLAY_FORMAT`] when [`SessionOptions`] changes shape, and read the old one into the new. The cell's content,
/// push-to-talk and relay settings have no field in either format: they ride in the internet field
/// (`options::CellOptions`).
pub const OPTIONS_FORMAT: u16 = 7;
/// The replay log's magic.
pub const REPLAY_MAGIC: [u8; 4] = *b"NGRL";
/// The newest replay-log format. Bump it when a replay type or [`SessionOptions`] changes shape, and read the old one
/// into the new. The writer takes the oldest format that holds the log ([`encode_replay_header`]); formats below 10
/// are refused ([`Saved::oldest`]). A log may hold the records of every format up to its own. Format 19 adds the
/// dedicated headset jack to the supported plug records.
pub const REPLAY_FORMAT: u16 = 19;
/// Format 18 adds the kept SIM card among the header's start media ([`SIM_SLOT`]).
const REPLAY_KEPT_SIM: u16 = 18;
/// The slot the kept SIM card's contents are pinned under in the header's start media, as the session is given them.
pub const SIM_SLOT: &str = "sim";
/// Format 17 adds the relay's answers ([`Command::RelayAnswer`], the internet port's
/// [`payload::NetOutcome::Address`]).
const REPLAY_RELAY: u16 = 17;
/// Format 14 adds the multimedia messages ([`Command::MmsIn`], [`Command::MmsEcho`]). Read, not written: a session
/// with the internet for the phone is written as [`REPLAY_OTA`].
const REPLAY_MMS: u16 = 14;
/// Format 15 adds a suite offered over the air ([`Command::OtaOffer`]).
const REPLAY_OTA: u16 = 15;
/// Format 12 adds the push-to-talk link's frames ([`Command::PocFrame`]).
const REPLAY_POC: u16 = 12;
/// Format 13 adds the built-in sounds the host gives: the header's [`BlobKind::Sounds`] and a sound's supply
/// ([`ReplayEntry::Supply`] of kind [`payload::InputKind::Sound`]).
const REPLAY_SOUNDS: u16 = 13;
/// Format 16 adds an identified accessory put in or pulled out at the Pop-Port ([`Command::Plug`] with the rows of
/// [`PlugAt::RECORDED`] after format 10's three).
const REPLAY_PLUG: u16 = 16;

/// Which saved file a format number belongs to, as a refusal by number ([`ProtoError::Format`]) names it. The options
/// have a format but are not a file: the replay log holds them.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Saved {
    /// A replay log ([`encode_replay_header`]).
    ReplayLog,
}

impl Saved {
    /// What the file is, as a refusal names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Saved::ReplayLog => "replay log",
        }
    }

    /// The newest format this build writes ([`REPLAY_FORMAT`]).
    #[must_use]
    pub const fn format(self) -> u16 {
        match self {
            Saved::ReplayLog => REPLAY_FORMAT,
        }
    }

    /// The oldest format this build reads; older ones predate the first release and are refused by number. Keep it as
    /// formats are added: a new format reads this one and those between.
    #[must_use]
    pub const fn oldest(self) -> u16 {
        match self {
            Saved::ReplayLog => 10,
        }
    }
}

fn format_prefix(bytes: &[u8]) -> Result<(u16, &[u8]), ProtoError> {
    let (v, rest) = bytes.split_at_checked(2).ok_or(ProtoError::Truncated)?;
    Ok((u16::from_le_bytes([v[0], v[1]]), rest))
}

/// Options format 6, in a log of format 10 (`wire6`).
const OPTIONS_UNFITTED: u16 = 6;
/// Format 10: the header as `wire6` writes it, with options format 6.
const REPLAY_UNFITTED: u16 = 10;
/// Format 11: the current header, with options format 7 (an accessory fitted); no records beyond format 10's.
const REPLAY_FITTED: u16 = 11;
/// Whether a log's header names the built-in sounds: its records may hold a sound's supply, and it is written as
/// [`REPLAY_SOUNDS`] or later.
fn sounds_on(h: &ReplayHeader) -> bool {
    h.blobs.iter().any(|(k, _)| *k == BlobKind::Sounds)
}

/// Whether a session with options `o` runs the push-to-talk service (`--net poc=on` with the internet): its log may
/// hold the link's frames, and is written as [`REPLAY_POC`] or later.
fn poc_on(o: &SessionOptions) -> bool {
    o.net.cell.poc_on()
}

/// Whether a session with options `o` has the internet for the phone (a GPRS cell with the operator's internet): its
/// log may hold multimedia messages and suites offered over the air, and is written as [`REPLAY_OTA`] or later.
fn mms_on(o: &SessionOptions) -> bool {
    o.net.cell.mms_on()
}

/// Whether a session with options `o` makes its phone with the Pop-Port fitted (an identified accessory, or `empty`):
/// an identified accessory may be put in or pulled out while it runs, so its log is written as [`REPLAY_PLUG`] or
/// later.
fn pop_port_on(o: &SessionOptions) -> bool {
    o.board.fitted.iter().any(|f| f.connector.0 == POP_PORT)
}

/// The connector an identified accessory is fitted at, and plugged into.
const POP_PORT: &str = "pop-port";

/// Whether a log's session started with a kept SIM card: it is written as [`REPLAY_KEPT_SIM`] or later.
fn sim_kept(h: &ReplayHeader) -> bool {
    h.start_media.iter().any(|(s, _)| s.0 == SIM_SLOT)
}

/// Whether a session with options `o` has the relay (`--net relay=on` with the internet through the host on a GPRS
/// cell): its log may hold the relay's answers and the internet port's addresses, and is written as [`REPLAY_RELAY`]
/// or later.
fn relay_on(o: &SessionOptions) -> bool {
    o.net.cell.relay_on()
}

/// The start of a replay log: [`REPLAY_MAGIC`], its format and the header. The format is the oldest that holds the
/// log: 10 for a session with nothing fitted, no push-to-talk, no built-in sounds, no internet for the phone and a new
/// SIM card; otherwise 19 with a dedicated headset jack, 18 with a kept SIM card, 17 with the relay, 16 with
/// the Pop-Port fitted, 15 with the internet for the phone, 13 with the built-in sounds, 12 with push-to-talk,
/// else 11.
///
/// # Errors
/// [`ProtoError::Encode`] if postcard refuses the value (it does not).
pub fn encode_replay_header(header: &ReplayHeader) -> Result<Vec<u8>, ProtoError> {
    let mut out = Vec::from(REPLAY_MAGIC);
    let poc = poc_on(&header.options);
    let mms = mms_on(&header.options);
    let sounds = sounds_on(header);
    let relay = relay_on(&header.options);
    let sim = sim_kept(header);
    match wire6::HeaderV10Ref::of(header) {
        Some(v10) if !poc && !mms && !sounds && !sim && !header.headset_jack => {
            out.extend_from_slice(&REPLAY_UNFITTED.to_le_bytes());
            postcard::to_extend(&v10, out)
        }
        _ => {
            let format = if header.headset_jack {
                REPLAY_FORMAT
            } else if sim {
                REPLAY_KEPT_SIM
            } else if relay {
                REPLAY_RELAY
            } else if pop_port_on(&header.options) {
                REPLAY_PLUG
            } else if mms {
                REPLAY_OTA
            } else if sounds {
                REPLAY_SOUNDS
            } else if poc {
                REPLAY_POC
            } else {
                REPLAY_FITTED
            };
            out.extend_from_slice(&format.to_le_bytes());
            postcard::to_extend(header, out)
        }
    }
    .map_err(|_| ProtoError::Encode)
}

/// One record of a replay log, to append to it.
///
/// # Errors
/// [`ProtoError::Encode`] if postcard refuses the value (it does not).
pub fn encode_replay_record(record: &ReplayRecord) -> Result<Vec<u8>, ProtoError> {
    postcard::to_allocvec(record).map_err(|_| ProtoError::Encode)
}

/// A replay log's header as formats 11 to 19 write it, and the bytes after it. An option value this build does not know
/// is refused by the option's name. Not inlined: the two header readers keep separate frames.
#[inline(never)]
fn replay_header(rest: &[u8]) -> Result<(ReplayHeader, &[u8]), ProtoError> {
    postcard::take_from_bytes(rest).map_err(|_| cell::unknown_value(rest, OPTIONS_FORMAT).unwrap_or(ProtoError::Decode))
}

/// A format-10 header read into a [`ReplayHeader`], and the bytes after it (`wire6`).
#[inline(never)]
fn replay_header_10(rest: &[u8]) -> Result<(ReplayHeader, &[u8]), ProtoError> {
    postcard::take_from_bytes::<wire6::HeaderV10>(rest)
        .map(|(h, r)| (ReplayHeader::from(h), r))
        .map_err(|_| cell::unknown_value(rest, OPTIONS_UNFITTED).unwrap_or(ProtoError::Decode))
}

/// Reads a whole replay log: its header and its records in order.
///
/// # Errors
/// [`ProtoError::BadMagic`], [`ProtoError::Truncated`], [`ProtoError::Format`] (a format this build does not read),
/// [`ProtoError::Value`] (an option value this build does not know) or [`ProtoError::Decode`] (also a record cut
/// short: a log whose writer died mid-record is refused, not shortened).
pub fn decode_replay(bytes: &[u8]) -> Result<(ReplayHeader, Vec<ReplayRecord>), ProtoError> {
    let (header, mut rest) = split_replay(bytes)?;
    let mut records = Vec::new();
    while !rest.is_empty() {
        let (rec, r) = postcard::take_from_bytes(rest).map_err(|_| ProtoError::Decode)?;
        records.push(rec);
        rest = r;
    }
    Ok((header, records))
}

/// A replay log's header, and its records' bytes after it, unread: what a log is written again from with another header
/// ([`encode_replay_header`], then the same bytes).
///
/// # Errors
/// As [`decode_replay`]'s, of the header alone.
pub fn split_replay(bytes: &[u8]) -> Result<(ReplayHeader, &[u8]), ProtoError> {
    let rest = match bytes.strip_prefix(&REPLAY_MAGIC) {
        Some(r) => r,
        None if bytes.len() < REPLAY_MAGIC.len() => return Err(ProtoError::Truncated),
        None => return Err(ProtoError::BadMagic),
    };
    let (format, rest) = format_prefix(rest)?;
    match format {
        REPLAY_FORMAT => replay_header(rest).map(|(mut header, records)| {
            header.headset_jack = true;
            (header, records)
        }),
        REPLAY_KEPT_SIM | REPLAY_RELAY | REPLAY_PLUG | REPLAY_OTA | REPLAY_MMS | REPLAY_SOUNDS | REPLAY_POC
        | REPLAY_FITTED => replay_header(rest),
        REPLAY_UNFITTED => replay_header_10(rest),
        _ => Err(ProtoError::Format(Saved::ReplayLog, format)),
    }
}
