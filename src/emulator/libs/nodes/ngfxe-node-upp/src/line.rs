// SPDX-License-Identifier: MPL-2.0

//! What the FM receiver's two outputs carry ([`ngfxe_part_wireless::outputs`]), told to the board's other node on a
//! board that wires them to a chip there. The far end makes the sound from the words.
//!
//! The words follow from the receiver's registers and its supply, so nothing here is state: a loaded node tells them
//! again. A build that joins no nodes (without the feature `line-out`) has nothing of it but the names.

use alloc::vec::Vec;

use ngfxe_emu_core::{LinkItem, PortId};

use crate::devs::Devs;

/// The node's port at the end `pin` of a board link of `kind` that the node drives (`out`), by the name of the
/// receiver's pin. `None`: it is no output of the receiver.
#[cfg(feature = "line-out")]
#[must_use]
pub fn port_of(kind: ngfxe_desc::LinkKind, out: bool, pin: &str) -> Option<PortId> {
    match (kind, pin) {
        (ngfxe_desc::LinkKind::Net(ngfxe_desc::NetRole::Signal), "VAFL") if out => Some(LEFT),
        (ngfxe_desc::LinkKind::Net(ngfxe_desc::NetRole::Signal), "VAFR") if out => Some(RIGHT),
        _ => None,
    }
}

/// The port of the receiver's left output.
pub const LEFT: PortId = PortId(7);
/// The port of its right one.
pub const RIGHT: PortId = PortId(8);

/// What the links were last told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineOut {
    /// The receiver's registers then, and whether it had no supply; `None` before the first time.
    #[cfg(feature = "line-out")]
    told: Option<([u8; 5], bool)>,
}

#[cfg(feature = "line-out")]
impl LineOut {
    /// Nothing told yet.
    pub(crate) const fn new() -> LineOut {
        LineOut { told: None }
    }

    /// What the receiver stands at; `None` on a board without one whose registers say it.
    fn stands(d: &Devs) -> Option<([u8; 5], bool)> {
        match &d.tuner.as_ref()?.tuner {
            crate::ports::FmTuner::Tea5767(t) => Some((*t.registers(), d.uem.purx())),
            crate::ports::FmTuner::Tea5757 { .. } => None,
        }
    }

    /// Whether the links are to be told.
    #[inline]
    pub(crate) fn waits(&self, d: &Devs) -> bool {
        LineOut::stands(d) != self.told
    }

    /// Tells the links, where the receiver changed.
    pub(crate) fn sends(&mut self, d: &Devs, out: &mut Vec<(PortId, LinkItem)>) {
        let now = LineOut::stands(d);
        if now == self.told {
            return;
        }
        self.told = now;
        let playing = d.tuner.as_ref().filter(|_| now.is_some_and(|(_, off)| !off));
        let playing = playing.and_then(|t| Some((t, t.playing()?)));
        let words =
            ngfxe_part_wireless::outputs::words(playing.map(|(_, i)| i), playing.is_some_and(|(t, i)| t.in_stereo(i)));
        for (port, word) in [LEFT, RIGHT].into_iter().zip(words) {
            out.push((port, LinkItem::Word(word.into())));
        }
    }
}

#[cfg(not(feature = "line-out"))]
impl LineOut {
    /// Nothing.
    pub(crate) const fn new() -> LineOut {
        LineOut {}
    }

    /// Nothing is.
    #[inline(always)]
    pub(crate) const fn waits(&self, _: &Devs) -> bool {
        false
    }

    /// Nothing is told.
    #[inline(always)]
    pub(crate) const fn sends(&mut self, _: &Devs, _: &mut Vec<(PortId, LinkItem)>) {}
}
