// SPDX-License-Identifier: MPL-2.0

//! The session protocol, readable without a machine: commands, events, options, saved formats, the PCM data plane,
//! stamp ids.
//!
//! A frontend and a session exchange these values, and the replay log keeps them on disk. The apps' model,
//! `ngfxe run`'s arguments, the internet's fetcher and the gateway build or read them with no machine linked. The apps'
//! own protocol between a page and its core (JSON with generated TypeScript) is `ngfxe-app-proto`, which carries these
//! values. The feature `testing`, never in a product's build, adds seeded values of every API type for the round-trip
//! tests.
//!
//! # The data plane
//!
//! A chunk of sound is one [`Tag`] byte and a fixed little-endian header, so an audio worklet reads PCM without a
//! decoder (a transferred `ArrayBuffer` on the web):
//!
//! | Tag | Then |
//! |---|---|
//! | [`Tag::Pcm`] `0x11` | a 16-byte [`PcmHeader`] (channels, rate, the first sample's index), then signed 16-bit little-endian samples |
//!
//! # Values
//!
//! A value is postcard (serde's data model, varints, no self-description: both ends are built from one tree).
//! [`encode_value`] and [`decode_value`] take one value (what a blob is hashed over, what a replay log's store keeps);
//! the formats below cover what is kept on disk.
//!
//! # On disk
//!
//! The replay log ([`encode_replay_header`], [`encode_replay_record`], [`decode_replay`]): the magic [`REPLAY_MAGIC`],
//! its format (u16, little-endian: the oldest of 10 to [`REPLAY_FORMAT`] that holds the log), the postcard header with
//! the session's options first ([`OPTIONS_FORMAT`]), then postcard records appended as the session emits them.
//!
//! A format changes with a shape, and a log once written stays readable: a new format reads the older ones into its
//! types. An option added since format 21 is held by its name, and needs no new format. Replay formats before 10
//! (options formats before 6) predate the first release and are not read. A log of such a format, of a newer build or
//! of a format no build wrote is refused by its number ([`ProtoError::Format`], [`Saved`]).
//!
//! `no_std` + `alloc`; nothing here panics on a malformed message.

#![no_std]

extern crate alloc;

pub mod api;
pub mod common;
pub mod factory;
pub mod options;
pub mod payload;
pub mod plane;
pub mod relay;
mod saved;
#[cfg(feature = "testing")]
pub mod testing;

/// What a cell broadcast holds, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::broadcast;
/// The hosted gateway's routes and wire versions, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::gateway;
/// The internet port's bound, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::internet;
/// The push-to-talk link's wire facts, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::poc;
/// A position request's notice, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::position;
/// What a service message holds, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::push;
/// What a special text holds, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::smart;
/// A text's alphabets and parts, from `ngfxe-net-vocab`.
pub use ngfxe_net_vocab::sms;

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use serde::{Deserialize, Serialize};

pub use api::{BlobKind, Command, Event, ReplayEntry, ReplayHeader, ReplayRecord, Report};
pub use common::{
    AccessoryId, ConnectorId, DisplayId, HostPath, KeyId, LightChange, Lights, LinkId, MediaSlot, PlugAction, PlugAt,
    PoseId, RtcState, SensorId, Stream,
};
pub use factory::{FACTORY_REV, FACTORY_STAMP_SCHEMA, OF_FACTORY_REV};
pub use options::SessionOptions;
pub use plane::{PcmHeader, PcmSamples, Tag};
pub use saved::{
    OPTIONS_FORMAT, REPLAY_FORMAT, REPLAY_MAGIC, SIM_SLOT, Saved, decode_replay, encode_replay_header,
    encode_replay_record, split_replay,
};

/// Why a message was refused.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProtoError {
    /// The data-plane message is empty or starts with another tag.
    WrongTag,
    /// The message is shorter than its header, or its payload does not match the header.
    Truncated,
    /// A header field is out of range (zero channels, a zero rate, a reserved byte set).
    BadHeader,
    /// Postcard could not encode the value.
    Encode,
    /// Postcard could not decode the payload, or bytes were left over after it.
    Decode,
    /// A replay log does not start with [`REPLAY_MAGIC`].
    BadMagic,
    /// A replay log of a format this build does not read: a newer build's, one before [`Saved::oldest`], or one no
    /// build wrote.
    Format(Saved, u16),
    /// A replay log's header names a value this build does not know (a newer build's) for one of its options. The only
    /// such option is the cell's internet field, which also holds the content, push-to-talk and relay settings
    /// (`options::CellOptions`).
    Value {
        /// The option, as a refusal names it (with its command-line spelling).
        option: &'static str,
        /// The value the record holds.
        value: u32,
        /// How many values this build knows: 0 to `known` − 1.
        known: u32,
    },
    /// A replay log's header names an option this build does not know (a newer build's), as format 23 holds options.
    UnknownOption(String),
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProtoError::WrongTag => f.write_str("the message does not start with the expected tag"),
            ProtoError::Truncated => f.write_str("the message is shorter than its header says"),
            ProtoError::BadHeader => f.write_str("a header field is out of range"),
            ProtoError::Encode => f.write_str("the value could not be encoded"),
            ProtoError::Decode => f.write_str("the payload could not be decoded"),
            ProtoError::BadMagic => f.write_str("not a replay log (no NGRL magic)"),
            ProtoError::Format(saved, n) => {
                let (oldest, now) = (saved.oldest(), saved.format());
                write!(f, "the {} is of format {n}, ", saved.name())?;
                f.write_str(if *n > now {
                    "a newer build's"
                } else if (1..oldest).contains(n) {
                    "from before the first release"
                } else {
                    "which no build wrote"
                })?;
                if oldest == now {
                    write!(f, "; this build reads format {now}")
                } else {
                    write!(f, "; this build reads formats {oldest} to {now}")
                }
            }
            ProtoError::Value { option, value, known } => write!(
                f,
                "the record names value {value} for {option}, which this build does not know (it knows 0 to {}): a \
                 newer build's",
                known.saturating_sub(1)
            ),
            ProtoError::UnknownOption(name) => write!(
                f,
                "the replay log has the option {name:?}, which this build does not know: a newer build's"
            ),
        }
    }
}

impl core::error::Error for ProtoError {}

/// Postcard of exactly `bytes`: nothing may be left over.
fn whole<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, ProtoError> {
    let (value, rest) = postcard::take_from_bytes(bytes).map_err(|_| ProtoError::Decode)?;
    if rest.is_empty() {
        Ok(value)
    } else {
        Err(ProtoError::Decode)
    }
}

/// The postcard bytes of a protocol value, without a tag: what a blob (a supplied camera scene, a replay record) is
/// hashed over, so one value always has one digest.
///
/// # Errors
/// [`ProtoError::Encode`] if postcard refuses the value (it does not for this crate's types).
pub fn encode_value<T: Serialize>(value: &T) -> Result<Vec<u8>, ProtoError> {
    postcard::to_allocvec(value).map_err(|_| ProtoError::Encode)
}

/// Reads [`encode_value`]'s bytes back: exactly one value (a live input's blob in a replay log's store).
///
/// # Errors
/// [`ProtoError::Decode`] if postcard cannot decode the bytes, or bytes are left over after the value.
pub fn decode_value<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, ProtoError> {
    whole(bytes)
}
