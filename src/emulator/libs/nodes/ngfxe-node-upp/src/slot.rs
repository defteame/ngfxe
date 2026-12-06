// SPDX-License-Identifier: MPL-2.0

//! The node's DSP slot: what sits behind the MDI, chosen per session and dispatched with one `match` per call
//! ([`DspSlot`]: `ngfxe-dsp`'s [`ngfxe_dsp::DspSlot`] with this node's implementations).
//!
//! | Variant | What | Agent 1 |
//! |---|---|---|
//! | `Hle` | the MDI's HLE at the device phase's DSP slot; the default | gated for good (or not registered) |
//! | `Null` | nothing: the rings are never serviced | gated for good |
//! | `Replay` | a recorded transcript driven into the mailbox at the HLE's slot | gated for good |
//! | `Lle` | the Lead3 running the die's DSP image, through item 16b ([`crate::lle`]) | runs |
//! | `Shadow` | the LLE driving, the HLE predicting from the tap, a comparator between them ([`crate::lle::shadow`]) | runs |
//!
//! The slot implements `ngfxe_dsp::MailboxModel`, the timed model's hooks: the DSPMIF write inside the MCU's access,
//! the CTSI's registered event, the device-phase tick and its due time, silence and reset, with the HLE's back doors
//! lent as ports (`DspPorts`). The DSP agent is a separate `Processor` + `RunOn<B>` over the node's DSP bus, with
//! another borrow and another caller (item 16b). Never fold one into the other: that would lend every port to the
//! agent or every view to the HLE.
//!
//! The `Lle` arm holds nothing: no hook, no section, no due time; the LLE's hold, events and work arrive as nets and
//! bus accesses. The Lead3 belongs to the node ([`crate::lle::LleAgent`], beside the ARM), as it runs on the fabric
//! that holds the slot.
//!
//! The `Shadow` arm runs agent 1 as `Lle` does; its slot half ([`ShadowSlot`]) holds the predictor and the comparator.
//! To the machine it looks like `Lle`: no DSPMIF write, no CTSI event (the DSP's RET), no section, no due time (the
//! predictor's due enters neither the quiet window nor the sleep bound). It passes those two events, the reset, the
//! power going and the device phase (which brings the predictor to `now`) to the predictor, with its ports private
//! (`ngfxe_dsp::ShadowHalf`).

use alloc::boxed::Box;

use ngfxe_dsp::ReplayDsp;
use ngfxe_dsp_hle_mdi::HleDsp;
use ngfxe_emu_core::lle::LlePart;

use crate::lle::shadow::ShadowSlot;

/// Whether the node's stand-in knows the DSP program `program` (its audio layouts were measured on it). A build may
/// default to the stand-in only for a program it knows.
#[must_use]
pub fn hle_knows(program: &ngfxe_digest::CodeId) -> bool {
    ngfxe_dsp_hle_mdi::knows(program)
}

/// What sits behind the MDI: the HLE and a replay, boxed; `Shadow`'s predictor and comparator as an LLE-mode part.
pub type DspSlot = ngfxe_dsp::DspSlot<Box<HleDsp>, Box<ReplayDsp>, LlePart<ShadowSlot>>;
