// SPDX-License-Identifier: MPL-2.0

//! The page's host switches onto a session, the only way a feature flag reaches a phone
//! (`ngfxe_app_model::flags::switches`; the page's `hello` carries them as `xlat` and `speed`): LLE mode's DSP
//! translator off, and the node's speed switches in order, onto inputs the session documents as not state
//! (`SessionInputs::dsp_interpret`, `SessionInputs::speed`: the machine runs the same either way). The web core's start
//! and the probe set them here; `tests/flags.rs` opens a phone under every value of every flag and requires the same
//! canonical options.

use ngfxe_emu_session::SessionInputs;

/// `inputs` with the host switches: `xlat` false turns LLE mode's translator off (the DSP's code interpreted alone);
/// `speed`, the node's speed switches, each set as given, in order.
pub fn apply(inputs: &mut SessionInputs, xlat: bool, speed: &[(String, bool)]) {
    inputs.dsp_interpret = !xlat;
    inputs.speed = speed.to_vec();
}
