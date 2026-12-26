// SPDX-License-Identifier: MPL-2.0

//! An identified accessory at the Pop-Port (`--fit pop-port=ACCESSORY`): the line's engine and the accessory on it
//! (`ngfxe_subsys_accline`, shared with the UPP's node), wired here. TIKU's PUP has the UPP's engine at the UPP's
//! offsets, and 05.50's driver and accessory server work it as the UPP's builds do \[C:fw: the driver at `0xCE0CA`, the
//! server at `0xAF5C0`\], at a pace of its own ([`Pace::TIKU`]): PUP's accesses of its registers reach it
//! (`crate::ports::Genio`), the power chip's conversions of the line and its supply too (`crate::ports::UemPeers`), and
//! it is ticked at its due (`crate::fabric`). The driver's waits run on Timer0 (`crate::wiring::TIMER_LINES`).
//!
//! The supply is the UEMEK's output, its second device's register `0x19` bit 7 \[C:run: 05.50 sets it after its six reads
//! of the line with a headset put in, and clears it once it knows the headset for a plain one\].
//!
//! The same register's bit 10 takes the line off the power chip's HEADINT for the engine and gives it back: 05.50 sets
//! it before the engine's measurement and clears it once the accessory has answered \[C:run\]. An accessory in holds
//! the line low, so its coming back is an edge of HEADINT \[D: the server marks the next HEAD event as its own doing just
//! before it clears the bit, and drops that one; without the edge it drops the accessory's pulling out instead\]. No
//! edge comes as the bit is set \[D: the server would begin the identification again for ever\].
//!
//! An accessory's first input is its button, high while nobody presses it \[C:fw: the server takes the line's low as the
//! button pressed, for the headset, the loopset and the music stand alike; C:run: with it low the headset left in for a
//! second and a half began to dial by voice\]. The others read 0, as on the UPP's phones \[S\].
//!
//! Without the option there is no engine and no section, and PUP's latches answer as on a board without a Pop-Port.

use alloc::boxed::Box;
use alloc::format;

use ngfxe_desc::companion::uem::UemPin;
use ngfxe_desc::{CompanionPin, ConnectorKind, PointAt, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::surface::{Applied, PlugHow};
use ngfxe_ip_upp::pup::accline::Pace;
use ngfxe_subsys_accline::Vout;
pub use ngfxe_subsys_accline::{AccLineFit, AccessoryFit, SECTION};

use crate::TikuNode;

/// The UEMEK's device 2 register `0x19` ([`ngfxe_pmic_uem::uemek::VOUT_REG`]): the accessory line taken off HEADINT.
const LINE_TAKEN: u16 = 0x0400;

/// An accessory's inputs with nothing done to it: the button's line high.
const AT_REST: u8 = 0x01;

/// Where the Pop-Port's `VOUT` line on `n` switches the accessory supply; `None` without a Pop-Port `VOUT` line on the
/// power chip's output.
fn vout(n: &ResolvedNode) -> Option<Vout> {
    n.board
        .connectors
        .iter()
        .filter(|c| c.kind == ConnectorKind::PopPort)
        .flat_map(|c| c.points)
        .find(|p| p.line == "VOUT" && p.node == n.node.id)
        .and_then(|p| match p.at {
            PointAt::Companion {
                pin: CompanionPin::Uem(UemPin::Vout),
                ..
            } => Some(Vout::Uemek),
            _ => None,
        })
}

/// The accessory `fit` at the Pop-Port, its line reading `released` with nothing plugged in, its supply as the phone's
/// switch stands at power-on: off. `None` where none is fitted.
///
/// # Errors
///
/// The option on a board with no Pop-Port whose accessory supply is switched.
pub(crate) fn fitted(
    n: &ResolvedNode,
    fit: Option<AccessoryFit>,
    released: u16,
) -> Result<Option<Box<AccLineFit>>, NodeRefusal> {
    let Some(fit) = fit else {
        return Ok(None);
    };
    let Some(vout) = vout(n) else {
        return Err(NodeRefusal(format!(
            "--fit pop-port={}: this board has no Pop-Port whose accessory supply is switched",
            fit.id
        )));
    };
    let line = AccLineFit::new(fit, vout, released, crate::wiring::ACCLINE_FIQ);
    Ok(Some(Box::new(line.paced(Pace::TIKU).resting(AT_REST))))
}

impl crate::fabric::Fab {
    /// A load ended: without the line's section, the phone's own latches and supply set the line up with nothing on it
    /// ([`AccLineFit::restored_without`]).
    pub(crate) fn accline_loaded(&mut self) {
        let now = self.cx.now;
        let d = &mut self.d;
        if let Some(a) = d.accline.as_deref_mut()
            && !a.take_loaded()
        {
            let on = a.vout().on(&d.pup, &d.uem);
            a.restored_without(&mut d.pup.reg, on, now);
        }
    }
}

impl crate::devs::Devs {
    /// Whether an accessory line is fitted and taken off HEADINT for the engine ([`LINE_TAKEN`]).
    pub(crate) fn line_taken(&self) -> bool {
        self.accline.is_some()
            && self
                .uem
                .uemek()
                .is_some_and(|ek| ek.reg[ngfxe_pmic_uem::uemek::VOUT_REG] & LINE_TAKEN != 0)
    }
}

impl crate::fabric::Fab {
    /// After the CBUS's transfers, `taken` as [`crate::devs::Devs::line_taken`] was before them: the line given back
    /// with an accessory on it is an edge of HEADINT.
    pub(crate) fn line_given_back(&mut self, taken: bool) {
        let d = &mut *self.d;
        if taken && !d.line_taken() && d.accline.as_deref().is_some_and(|a| a.on_line().is_some()) {
            d.uem.accessory_line_event(&mut self.cx);
        }
    }
}

impl TikuNode {
    /// An identified accessory put in or pulled out at the Pop-Port ([`AccLineFit::plug`]); each edge of the line
    /// raises the power chip's HEAD event. Unsupported without the Pop-Port's engine.
    pub(crate) fn accessory_input(&mut self, word: u16, how: PlugHow) -> Applied {
        let f = &mut *self.fab;
        let Some(a) = f.d.accline.as_deref_mut() else {
            return Applied::Unsupported;
        };
        let Some(m) = a.plug(word, how, f.cx.now, f.cx.steps) else {
            return Applied::Nothing;
        };
        for _ in 0..m.edges {
            f.d.uem.accessory_line_event(&mut f.cx);
        }
        f.drain();
        Applied::Done { line: Some(m.line) }
    }
}
