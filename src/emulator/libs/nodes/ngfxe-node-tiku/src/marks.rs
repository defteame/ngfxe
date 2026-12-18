// SPDX-License-Identifier: MPL-2.0

//! What moved since the cores last took their inputs in, by cause (`crate::levers::PHASE_MARKS`). A device phase used
//! to mark the MCU's lines and the DSPs' inputs stale after its work whatever it did, so the next look worked the lines
//! out again through both controllers and both DSPs were sampled again. Now the node keeps the marks of what each core
//! last took in ([`Seen`]: the MCU's at its last look, the DSPs' at their last sampling), and a phase marks stale only
//! what differs from them now: the MCU's lines where theirs did, the DSPs where one of theirs did. A change made between
//! phases (a key, a host's raise, an access) is seen at the next phase as one the phase made.
//!
//! The marks are what a core reads at once:
//!
//! - the MCU's lines: the CTSI's IRQ and FIQ outputs into the two controllers, and each controller's line to the core;
//! - each DSP's interrupt lines (`crate::dsp::lines`: the CTSI's requests pending and unmasked on its side, on the
//!   C-DSP MFI's two requests);
//! - the DSP PLL's lock, its control word and its rate at its rated lock (the DSPs' clock);
//! - each DSP's hold at its interface, each DSP's bit of the system select (the rings' gate), and the power chip's mode.
//!
//! The last three move only through an access (an MCU's, a DSP's that is no quiet one) or the power path, which mark
//! both stale themselves; they are compared all the same. A look that finds the cascade as it was changes nothing (the
//! controllers count a line's rises, behaviour 11), and a sampling with the inputs as they were changes nothing
//! (`crate::levers::DSP_SAMPLE`'s rule), so leaving the marks of what did not move is exact.
//!
//! Each mark is a row of the rule with its own name, `phase-marks.ROW` ([`ROWS`]): a row off takes that mark out of
//! the rule, so its moves mark nothing stale, which is wrong, and the tests show each row needed.

use ngfxe_emu_core::{IrqInputs, PowerMode};
use ngfxe_ip_upp::dspmif::tiku::held;

use crate::devs::Devs;
use crate::dsp_bus::RINGS_BIT;

/// The row of the MCU's lines.
pub const MCU_LINES: u8 = 1;
/// The row of the C-DSP's lines.
pub const CDSP_LINES: u8 = 1 << 1;
/// The row of the A-DSP's lines.
pub const ADSP_LINES: u8 = 1 << 2;
/// The row of the DSP PLL's lock and rate.
pub const PLL: u8 = 1 << 3;
/// The row of the DSPs' holds.
pub const HOLDS: u8 = 1 << 4;
/// The row of the rings' bits.
pub const RINGS: u8 = 1 << 5;
/// The row of the power.
pub const POWER: u8 = 1 << 6;
/// Every row.
pub const ALL_ROWS: u8 = 0x7F;

/// The rows by name, for `phase-marks.ROW`.
pub const ROWS: [(&str, u8); 7] = [
    ("mcu-lines", MCU_LINES),
    ("cdsp-lines", CDSP_LINES),
    ("adsp-lines", ADSP_LINES),
    ("pll", PLL),
    ("holds", HOLDS),
    ("rings", RINGS),
    ("power", POWER),
];

/// The MCU's marks: the CTSI's IRQ and FIQ outputs, then the IRQ controller's line and the FIQ controller's.
pub type McuMarks = [bool; 4];

/// The DSPs' marks.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DspMarks {
    /// Each DSP's interrupt lines, C-DSP first.
    lines: [IrqInputs; 2],
    /// The DSP PLL's lock, its control word, its rate at its rated lock (numerator, denominator, reference).
    pll: (bool, u16, Option<(u64, u64, u32)>),
    /// Each DSP's hold at its interface.
    holds: [bool; 2],
    /// Each DSP's bit of the system select.
    rings: [u16; 2],
    /// The power chip's mode.
    power: PowerMode,
}

/// What the cores last took in: the MCU's marks at its last look, the DSPs' at their last sampling; `None` before the
/// first.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// At the MCU's last look.
    pub mcu: Option<McuMarks>,
    /// At the DSPs' last sampling.
    pub dsps: Option<DspMarks>,
}

/// The MCU's marks of `d` now.
#[must_use]
#[inline]
pub fn mcu_of(d: &Devs) -> McuMarks {
    [
        d.ctsi.irq_active(),
        d.ctsi.ctsi.fiq_active(),
        d.icv.line(),
        d.ficv.line(),
    ]
}

/// The DSPs' marks of `d` now.
#[must_use]
#[inline]
pub fn dsps_of(d: &Devs) -> DspMarks {
    let pll = &d.pll[0];
    let sssr = d.ctsi.ctsi.system_select();
    DspMarks {
        lines: [crate::dsp::lines(d, 0), crate::dsp::lines(d, 1)],
        pll: (
            pll.locked,
            pll.pllcr,
            pll.lle.as_deref().map(|l| (l.rate_num, l.rate_den, l.ref_hz)),
        ),
        holds: [held(&d.dspmif[0]), held(&d.dspmif[1])],
        rings: RINGS_BIT.map(|b| (sssr >> b) & 1),
        power: d.uem.power_state(),
    }
}

/// What has moved since `seen`, as `d` stands, with the rows `rows` on: the MCU's lines, the DSPs. What no core has
/// taken in yet has moved; the power marks both.
#[must_use]
#[inline]
pub fn moved(seen: &Seen, d: &Devs, rows: u8) -> (bool, bool) {
    let on = |r: u8| rows & r != 0;
    let mcu = match seen.mcu {
        Some(m) => on(MCU_LINES) && m != mcu_of(d),
        None => true,
    };
    let (dsps, power) = match seen.dsps {
        Some(b) => {
            let a = dsps_of(d);
            (
                (on(CDSP_LINES) && b.lines[0] != a.lines[0])
                    || (on(ADSP_LINES) && b.lines[1] != a.lines[1])
                    || (on(PLL) && b.pll != a.pll)
                    || (on(HOLDS) && b.holds != a.holds)
                    || (on(RINGS) && b.rings != a.rings),
                on(POWER) && b.power != a.power,
            )
        }
        None => (true, false),
    };
    (mcu || power, dsps || power)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_row_has_its_own_bit() {
        let all = ROWS.iter().fold(0, |m, (_, b)| {
            assert_eq!(m & b, 0, "a bit twice");
            m | b
        });
        assert_eq!(all, ALL_ROWS);
    }
}
