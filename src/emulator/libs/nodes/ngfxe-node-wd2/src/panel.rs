// SPDX-License-Identifier: MPL-2.0

//! The panel behind the display port: the display module the board fits there, on the controller its drivers' commands
//! describe, `ngfxe-part-display`'s [`Dcs16`] (the 7610's 4850831: 176 × 208, DCS with 16-bit addresses), fed through
//! the PDA generation's 8080 transport, [`Parallel8080`]: each `FIFO` word with the port's set-up word (`INIT1`) beside
//! it, a read giving the panel's next byte \[D: the same display port as TIKU's\]. The boot code's start, its white
//! frame, `lcd.ldd`'s updates by the CPU and by the DMA's display transfer ([`crate::fabric`]) all reach it, and its
//! glass is the node's display.
//!
//! The panel's id is not read: it answers zero \[S\], which the boot and `lcd.ldd` sort as an unknown panel, their
//! class 1. A unit runs with class 1 too \[C:hw: its variant object's word at +0x7C, where the kernel keeps the boot's
//! class\]; class 1 is also the id (0x83, 0x01)'s, so the unit's id stays unknown. Its reset line, on PUP's GenIO 4 by
//! the board's record, is not wired, so the panel stays out of reset from power-on. Known-limitations row:
//! `ngfxe-node-wd2::panel`.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::ToString;

use ngfxe_desc::soc::wd2::Wd2Point;
use ngfxe_desc::{Attach, PartRef, ResolvedNode};
use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::Effects;
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_ip_wd2::dif::DifPorts;
use ngfxe_part_display::Parallel8080;
use ngfxe_part_display::dcs16::{Dcs16, dcs16_panel_by_name};

/// The panel's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the panel: its id zero, its reset line not wired
    Fidelity {
        device: "panel",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The panel on the display port: the controller and the transport.
#[derive(Clone, Debug)]
pub struct PanelOnDif {
    /// The controller and its glass.
    pub lcd: Dcs16,
    /// The 8080 transport.
    pub bus: Parallel8080,
}

impl PanelOnDif {
    /// The panel at `n`'s display port, at power-on: the module the board fits there, by its display model (in a frame
    /// of its own: the build's frame holds the models).
    ///
    /// # Errors
    ///
    /// A refusal in words: no display module at the port, or two; a module no model of `ngfxe-part-display` answers; a
    /// board that shows a part of the panel's cells alone, which the model cannot; the panel's RAM not to be had.
    #[inline(never)]
    pub fn new(n: &ResolvedNode) -> Result<Box<PanelOnDif>, NodeRefusal> {
        let err = |why: &str| NodeRefusal(format!("the display port: {why}"));
        let mut at = n.node.parts.iter().copied().flat_map(|p| {
            p.attach.iter().filter_map(move |a| match a {
                Attach::Wd2(Wd2Point::Dif { view, .. }) => Some((p, view)),
                _ => None,
            })
        });
        let (part, view) = at.next().ok_or_else(|| err("no display module attaches there"))?;
        if at.next().is_some() {
            return Err(err("two parts attach there, and the WD2 node models one"));
        }
        let Some(PartRef::Panel(module)) = part.fit.default_part() else {
            return Err(err("the part there is no display module"));
        };
        let model = module.model.require("the panel's display model");
        let model = model.map_err(|m| err(&m.to_string()))?;
        let p = dcs16_panel_by_name(model.0)
            .ok_or_else(|| err(&format!("no panel answers the display model {:?}", model.0)))?;
        let v = view.require("the controller cells the glass shows");
        let v = v.map_err(|m| err(&m.to_string()))?;
        if (v.org_row, v.org_col, v.rows, v.cols) != (0, 0, p.rows, p.cols) {
            return Err(err(&format!(
                "the glass shows {v:?}, and the model of panel {:?} its RAM whole, {} x {}",
                p.name, p.cols, p.rows
            )));
        }
        let lcd = Dcs16::new(p).map_err(|e| err(&format!("the panel's RAM: {e:?}")))?;
        Ok(Box::new(PanelOnDif {
            lcd,
            bus: Parallel8080::new(),
        }))
    }
}

/// The display port's panel: a `FIFO` word crosses the transport to the controller; a `FIFO` read gives its next byte.
impl DifPorts for PanelOnDif {
    fn on_word(&mut self, init1: u32, word: u32, _: &mut Effects) {
        self.bus.write_word(&mut self.lcd, init1, word);
    }

    fn read_word(&mut self, _: u32, fx: &Effects) -> Option<u32> {
        Some(self.bus.read_word(&mut self.lcd, fx))
    }
}
