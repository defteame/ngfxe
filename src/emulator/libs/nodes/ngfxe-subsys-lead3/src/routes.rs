// SPDX-License-Identifier: MPL-2.0

//! The DSP's interrupt routes: which of a node's interrupt requests reach which Lead3 vector ([`Route`]), and the
//! core's interrupt lines they make ([`lines`]). Each node keeps its routes as data read from its DSP's handlers (the
//! UPP node's `lle::rhea::DSP_ROUTES`, the TIKU node's one table per DSP) and says where a route's group is requested:
//! the UPP's CTSI hands the DSP's side already masked, TIKU's masks it per DSP.

use ngfxe_emu_core::IrqInputs;

/// One route of a node's interrupt requests to a Lead3 interrupt vector: which bits of which group feed it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Route {
    /// The group, from 0: the node's word of requests (the CTSI's `CTSIIIDR<group + 1>` on the UPP and TIKU).
    pub group: u8,
    /// Its bits that feed the vector.
    pub bits: u16,
    /// The Lead3's vector (its hardware request line is the core's: `ngfxe_cpu_c55x::int_line`).
    pub vector: u8,
    /// The sources, by their names where the firmware gives them.
    pub sources: &'static str,
}

/// The Lead3's interrupt lines from a node's requests through `routes`: a route's vector is asserted while any of its
/// bits is requested. `requested` gives a group's requested word (its masks applied); `line` maps a vector to the
/// core's input line (`ngfxe_cpu_c55x::int_line`; the chip-names rule: the node knows vectors, the core its lines).
#[must_use]
#[inline]
pub fn lines(routes: &[Route], requested: impl Fn(usize) -> u16, line: impl Fn(u8) -> Option<IrqInputs>) -> IrqInputs {
    let mut out = IrqInputs::NONE;
    for r in routes {
        if requested(usize::from(r.group)) & r.bits != 0
            && let Some(l) = line(r.vector)
        {
            out.set(l, true);
        }
    }
    out
}
