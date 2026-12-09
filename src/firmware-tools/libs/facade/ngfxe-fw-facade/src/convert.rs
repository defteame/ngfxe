// SPDX-License-Identifier: MPL-2.0

//! The core's types in the words and the forms the surfaces share.

use ngfxe_fw_core::vocab::count;
use ngfxe_fw_core::{KeyState, Verdict};
use ngfxe_fw_proto::VerdictDto;

/// A key's state, never a key (`recovered:anchor4`, `required`, …).
pub(crate) fn key_state(k: &KeyState) -> String {
    match k {
        KeyState::Recovered(m) => format!("{}:{}", k.id(), m.id()),
        KeyState::NotRecovered { tried } => format!("{} ({} tried)", k.id(), count(tried.len(), "method")),
        _ => k.id().to_owned(),
    }
}

/// A verdict as the protocol carries it: a node's integrity check's and a die check's.
pub(crate) fn verdict(v: Verdict) -> VerdictDto {
    match v {
        Verdict::Pass => VerdictDto::Pass,
        Verdict::Fail => VerdictDto::Fail,
        Verdict::NotApplicable => VerdictDto::NotApplicable,
        Verdict::Unverifiable => VerdictDto::Unverifiable,
    }
}
