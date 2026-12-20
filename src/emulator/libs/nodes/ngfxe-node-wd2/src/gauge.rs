// SPDX-License-Identifier: MPL-2.0

//! The current gauge's interrupt, where the board wires its pin (the CBUS point's `interrupt`): the gauge's
//! integration periods ([`Period`]) and the GPIO line its interrupt output, Zint, drives. After the CBUS master's tick
//! and at each period's end the node takes the periods to its tick and drives the line at the gauge's level; the
//! line's two interrupt sources follow its level as a direct key's do ([`crate::keys::join`]) \[C:fw: cbus.dll and the
//! cellular software both bind the line's high level, `IrqGPIO8High`\]. A board without the pin keeps the gauge's plain
//! register file and no line.

use ngfxe_part_power::zocus::Period;

use crate::fabric::Fab;

/// The gauge's interrupt on the node.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct GaugeIrq {
    /// The gauge's periods: state, the `zocus.period` section.
    pub period: Period,
    /// The GPIO line its interrupt output drives: wiring.
    pub line: u8,
}

impl GaugeIrq {
    /// The gauge's interrupt on GPIO `line`, no period running.
    pub(crate) const fn new(line: u8) -> GaugeIrq {
        GaugeIrq {
            period: Period::new(),
            line,
        }
    }
}

impl Fab {
    /// The gauge's periods taken to `now`, then its interrupt line driven at its level, the line's sources following.
    pub(crate) fn gauge_tick(&mut self, now: u64) {
        let hz = crate::TIME_BASE.step_hz();
        let d = &mut *self.d;
        let (Some(g), Some(z)) = (d.gauge_irq.as_mut(), d.zocus.as_mut()) else {
            return;
        };
        g.period.advance(z, now, hz);
        let (line, level) = (u32::from(g.line), z.interrupt());
        if (d.gpio.input >> line) & 1 != u32::from(level) {
            d.gpio.drive(line, Some(level));
            crate::keys::join(&d.cols, &d.pins, &mut d.gpio, &mut d.uif, &mut self.cx.fx);
            self.drain();
        }
    }
}
