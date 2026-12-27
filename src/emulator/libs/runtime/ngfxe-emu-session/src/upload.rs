// SPDX-License-Identifier: MPL-2.0

//! A picture the phone uploads, converted from the framework's form (`ngfxe_emu_core::upload`) to the protocol's
//! ([`Upload`]).

use ngfxe_emu_core::upload as core_upload;
use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::payload::Upload;

/// What the operator's picture server tells, as the session's event.
#[must_use]
pub(crate) fn event(u: core_upload::Upload) -> Event {
    Event::Upload(match u {
        core_upload::Upload::Coming { name, done, total } => Upload::Coming { name, done, total },
        core_upload::Upload::Here { name, data } => Upload::Here { name, data },
        core_upload::Upload::Broken => Upload::Broken,
    })
}
