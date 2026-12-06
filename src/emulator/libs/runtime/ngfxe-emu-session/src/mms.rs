// SPDX-License-Identifier: MPL-2.0

//! Multimedia messages converted between the framework's form (`ngfxe_emu_core::mms`, what a node's `PhoneIo` hands
//! on) and the protocol's ([`MmsPart`] in [`Command::MmsIn`](ngfxe_emu_proto::api::Command::MmsIn) and
//! [`Event::MmsSent`]). Both conversions are pure, so a replay converts the same.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::mms::{MmsMessage, MmsPart as Part};
use ngfxe_emu_proto::payload::MmsPart;

use ngfxe_emu_proto::api::Event;

/// A message for the phone, as the node takes it.
#[must_use]
pub(crate) fn message(from: &str, subject: &str, parts: &[MmsPart]) -> MmsMessage {
    MmsMessage {
        id: 0,
        from: String::from(from),
        to: Vec::new(),
        subject: String::from(subject),
        parts: parts
            .iter()
            .map(|p| Part {
                content_type: p.content_type.clone(),
                name: p.name.clone(),
                data: p.data.clone(),
            })
            .collect(),
    }
}

/// A message the phone sent, as the session's event.
#[must_use]
pub(crate) fn sent(m: MmsMessage) -> Event {
    Event::MmsSent {
        id: m.id,
        to: m.to,
        subject: m.subject,
        parts: m
            .parts
            .into_iter()
            .map(|p| MmsPart {
                content_type: p.content_type,
                name: p.name,
                data: p.data,
            })
            .collect(),
    }
}
