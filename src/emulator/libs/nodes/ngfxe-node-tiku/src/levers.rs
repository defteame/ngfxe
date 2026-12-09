// SPDX-License-Identifier: MPL-2.0

//! The node's speed switches (`PhoneIo::set_speed`): each makes a run faster and leaves the machine the same, so a
//! lever's switch off is its own reference (`ngfxe-bench exact`).
//!
//! - [`DSP_SAMPLE`]: the DSPs are sampled — their inputs read again and applied, `Lead3Agent::sample` — only where one
//!   can have moved since the last sampling. A DSP's inputs (its hold and the rings' gate, its interrupt lines, its
//!   clock, power, a reset) are the models' state, and every change to it marks the MCU's lines stale too: an MCU
//!   access to a device, a DSP's access to one, a mail line a DSP's run raised, a device phase that did work, the
//!   runner ending the quiet window with stale lines, a reset. So the node marks the DSPs stale at those same places,
//!   and at a power-off and a load. Where nothing marked them, a sampling would apply the inputs the DSPs already hold
//!   and change nothing, so each DSP's record only follows its core (its gate and local time). Off, the DSPs are
//!   sampled after every MCU run and every device phase.

use crate::node::TikuNode;

/// Sampling the DSPs only when an input can have moved.
pub const DSP_SAMPLE: &str = "dsp-sample";

/// Every switch, in this order.
pub const ALL: [&str; 1] = [DSP_SAMPLE];

/// The switches, and what they keep between calls. Not state: a load marks the DSPs stale.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Levers {
    /// [`DSP_SAMPLE`] is on.
    pub dsp_sample: bool,
    /// A DSP's input may have moved since the DSPs were last sampled.
    pub dsp_stale: bool,
}

impl Default for Levers {
    /// Every switch on; the DSPs stale.
    fn default() -> Levers {
        Levers {
            dsp_sample: true,
            dsp_stale: true,
        }
    }
}

impl TikuNode {
    /// The DSPs' part of refreshing the agents: sampled where an input can have moved (or with [`DSP_SAMPLE`] off),
    /// else each record follows its core.
    pub(crate) fn refresh_dsps(&mut self) {
        let l = self.fab.levers;
        if !l.dsp_sample || l.dsp_stale {
            self.sample_dsps();
        } else {
            self.follow_dsp(0);
            self.follow_dsp(1);
        }
    }

    /// Turns switch `name` on or off; `false` for a name the node does not have.
    pub(crate) fn set_lever(&mut self, name: &str, on: bool) -> bool {
        match name {
            DSP_SAMPLE => {
                self.fab.levers.dsp_sample = on;
                self.fab.levers.dsp_stale = true;
                true
            }
            _ => false,
        }
    }
}
