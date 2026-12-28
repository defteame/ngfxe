// SPDX-License-Identifier: MPL-2.0

//! The DSP slots of a resolved board, each with its default and what this build can run
//! (`docs/architecture/processors-and-dsp.md#which-runs-by-default`). This layer completes the catalogue's defaults and
//! offer (`ngfxe_catalogue::dsp`) with what the catalogue cannot see: whether the node's stand-in knows the DSP
//! program, and whether this build has LLE mode (the web's machine module leaves it out). A DSP whose program is a ROM
//! on the die runs its own code only when that ROM is among the supplied media (keyed `<node>.<slot>`).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_catalogue::Resolved;
use ngfxe_catalogue::dsp::{self, Slot};
use ngfxe_desc::{Board, Build, CodeId, DspImpl, FirmwarePairing, SocKind};

/// One DSP slot of a resolved board.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DspSlotInfo {
    /// Its path, `<node id>.<agent>` (`upp.dsp`).
    pub path: String,
    /// Its default: the build's override, else its pairing's rule, else the DSP's own code.
    pub default: DspImpl,
    /// What it can run in this build, the DSP's own code first.
    pub offered: Vec<DspImpl>,
    /// The id of the program the build's image holds for it, if recorded.
    pub program: Option<CodeId>,
    /// Whether it is on the board's step node, whose DSPs run what a session chooses. A DSP of another node runs its
    /// own code alone.
    pub step: bool,
}

impl DspSlotInfo {
    /// What the slot runs when the session is told nothing: its default if offered (always with LLE mode), else the
    /// first offered (the stand-in, if it admits the program). `None` when nothing is offered (no LLE mode and a program
    /// the stand-in does not admit).
    #[must_use]
    pub fn runs_when_told_nothing(&self) -> Option<DspImpl> {
        if self.offered.contains(&self.default) {
            Some(self.default)
        } else {
            self.offered.first().copied()
        }
    }
}

/// Whether the stand-in of `slot`'s node knows `program`. The UPP stand-in knows the programs its audio layouts were
/// measured on; a node without one, or left out of this build, knows none.
fn hle_knows(slot: &Slot, program: &CodeId) -> bool {
    match slot.node.silicon.soc {
        #[cfg(feature = "node-upp")]
        SocKind::Upp => ngfxe_node_upp::slot::hle_knows(program),
        #[cfg(not(feature = "node-upp"))]
        SocKind::Upp => knows_none(program),
        SocKind::Wd2 | SocKind::Tiku | SocKind::Omap1 | SocKind::Mad | SocKind::Rap => knows_none(program),
    }
}

/// A node with no stand-in knows no program.
const fn knows_none(_: &CodeId) -> bool {
    false
}

/// Every DSP slot of `r`'s board, in the board's order, with its default and its offer with `media`.
#[must_use]
pub fn dsp_slots(r: &Resolved, media: &[&str]) -> Vec<DspSlotInfo> {
    dsp_slots_on(r.board, r.build, r.pairing, media)
}

/// [`dsp_slots`] with the build and pairing given directly (the factory's recipe for a registered build).
#[must_use]
pub fn dsp_slots_on(
    board: &Board,
    build: Option<&Build>,
    pairing: Option<&FirmwarePairing>,
    media: &[&str],
) -> Vec<DspSlotInfo> {
    let caps = ngfxe_catalogue::CATALOGUE.capabilities();
    dsp::defaults(board, build, pairing)
        .into_iter()
        .map(|(slot, default)| {
            let mut offered = dsp::offered(caps, &slot, build, pairing, &hle_knows, media);
            // the DSP's own code needs LLE mode compiled in
            offered.retain(|i| *i != DspImpl::Lle || ngfxe_emu_core::lle::DSP_LLE);
            DspSlotInfo {
                program: dsp::program_of(&slot, build),
                step: slot.node.id == board.step_node.id,
                path: slot.path,
                default,
                offered,
            }
        })
        .collect()
}
