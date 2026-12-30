// SPDX-License-Identifier: MPL-2.0

//! What the translators of a machine of several nodes translated, as one file for a later session of the same firmware
//! to start warm from: a phone's folder keeps one, and a flash image brings one. An application engine's node makes it
//! with the modem's part in it (`ngfxe_node_omap1`'s `xlat_profile`). A machine of one node has its node's own, given
//! as the node is built and read from the inspector `xlat.profile`.

use alloc::vec::Vec;

use crate::any::AnyNode;

/// The profile of the machine of `nodes`; `None` for a machine of one node, and without translators.
#[must_use]
pub fn xlat_profile(nodes: &[AnyNode]) -> Option<Vec<u8>> {
    #[cfg(all(feature = "node-omap1", feature = "dsp-lle"))]
    if let [AnyNode::Upp(modem), AnyNode::Omap1(engine)] = nodes {
        return engine.xlat_profile(flash(modem), modem.dsp_xlat_profile().unwrap_or_default());
    }
    let _ = nodes;
    None
}

/// Warms the translators of the machine of `nodes` from earlier sessions' profiles ([`xlat_profile`]'s, back to back).
/// Whether one was taken: another firmware's or a damaged one is not, nor any by a machine of one node.
pub fn warm_xlat(nodes: &mut [AnyNode], profile: &[u8]) -> bool {
    #[cfg(all(feature = "node-omap1", feature = "dsp-lle"))]
    if let [AnyNode::Upp(modem), AnyNode::Omap1(engine)] = nodes {
        let Some(part) = engine.warm_xlat(flash(modem), profile) else {
            return false;
        };
        if !part.is_empty() {
            let _ = modem.warm_dsp_xlat(&part);
        }
        return true;
    }
    let _ = (nodes, profile);
    false
}

/// The modem's flash.
#[cfg(all(feature = "node-omap1", feature = "dsp-lle"))]
fn flash(modem: &ngfxe_node_upp::UppNode) -> &[u8] {
    use ngfxe_emu_core::PhoneIo as _;
    modem.medium(0).and_then(|m| m.as_slice()).unwrap_or_default()
}
