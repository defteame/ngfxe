// SPDX-License-Identifier: MPL-2.0

//! The phone's mailbox between a host that keeps it and the operator's mail service, converted between the framework's
//! form (`ngfxe_emu_core::mailbox`) and the protocol's ([`Mailbox`]). Both conversions are pure, so a replay converts
//! the same.

use ngfxe_emu_core::mailbox as core_mailbox;
use ngfxe_emu_proto::payload::{KeptMail, Mailbox};

/// The mailbox as the host kept it, as the node takes it.
#[must_use]
pub(crate) fn kept(m: &Mailbox) -> core_mailbox::Mailbox {
    core_mailbox::Mailbox {
        next: m.next,
        mails: m
            .mails
            .iter()
            .map(|k| core_mailbox::KeptMail {
                number: k.number,
                flags: k.flags,
                date: k.date,
                message: k.message.clone(),
            })
            .collect(),
    }
}

/// What the service holds, as the session's event carries it.
#[must_use]
pub(crate) fn held(m: core_mailbox::Mailbox) -> Mailbox {
    Mailbox {
        next: m.next,
        mails: m
            .mails
            .into_iter()
            .map(|k| KeptMail {
                number: k.number,
                flags: k.flags,
                date: k.date,
                message: k.message,
            })
            .collect(),
    }
}
