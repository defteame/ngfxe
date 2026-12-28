// SPDX-License-Identifier: MPL-2.0

//! The core's knobs: the page model, the status-register layout, the INTM window, what an access nothing decodes does,
//! the cost model and the instruction cache. A knob is a build fact of the core: the `lead3` section records each one,
//! and a snapshot taken under other knobs is refused ([`crate::state`]).
//!
//! Two presets: [`Config::lead3`], the firmware's machine, and [`Config::rev2`], the manuals' machine for their
//! conformance suites (the worked examples, the `Rev2` half of the row differential and the mode matrices).

use crate::cost::CostModel;
use crate::icache::ICacheModel;

/// How a data address gets its 7-bit main data page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PageModel {
    /// TI revision 2 (SPRU371F §2.6, §6.4): each pointer has a high part (`XARn = ARnH:ARn`, `XCDP = CDPH:CDP`),
    /// and the MMRs `0x2C`/`0x2D` are reserved \[C:doc\].
    Rev2 = 0,
    /// The Lead3's three main data page pointers: `MDP` (MMR `0x2B`, TI's later `DPH`) for direct and `k16` absolute
    /// accesses and for CDP, `MDP05` (MMR `0x2C`) for AR0–AR5 and `MDP67` (MMR `0x2D`) for AR6–AR7 \[C: SPRS076 Table
    /// 3-9 names the MMRs; R: TI US 6,658,578 the three pointers, US 6,363,470 Table 1 CDP's by MDP (`L3-CDP-PAGE`, a
    /// tripwire where MDP05 would differ); D: the reset handler's table reads land with it\]. The MMRs are in every
    /// main data page, not page 0 alone ([`crate::mmr`]).
    Lead3Mdp = 1,
}

/// Where the status bits sit, and what the C54x aliases protect: the delta register's per-bit table
/// (`ngfxe_c55x_deltas::STATUS_BITS`), read by [`crate::status`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum StatusLayout {
    /// SPRU371F Figure 2-16, every bit where revision 2 puts it, the aliases protecting its highlighted bits \[C:doc\].
    Rev2 = 0,
    /// The register's Lead3 reading ([`crate::status`]; `L3-ST1-LAYOUT`, `L3-ST0-LAYOUT`, `L3-ALIAS-OPEN`).
    Lead3 = 1,
}

/// When a change of INTM takes effect (SPRU371F §2.10.2.8): INTM "is updated in the execute phase of the pipeline"
/// \[C:doc\], so acceptance reads it five packets late ([`crate::Regs::intm_window`]), a clear under both knobs \[D\],
/// a set as the knob says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum IntmWindow {
    /// Cores older than revision 2.2: an interrupt may still be taken between the five instructions after the one that
    /// sets INTM \[C:doc\]; the Lead3 firmware pads its critical sections for it \[D\]. The default.
    Pre22 = 0,
    /// Revision 2.2 and later: no interrupt is taken after the INTM set instruction \[C:doc\].
    Rev22 = 1,
}

/// What a data or program access that nothing decodes does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Unmapped {
    /// Stop and report the address and the pc; both presets' default, as nothing measures what the silicon faults.
    Stop = 0,
    /// Raise BERRINT (vector 24, maskable, SPRU371F Table 2-12): a read returns 0 and a write is dropped \[S\]. Behind
    /// this knob only: injecting an interrupt into live firmware on a guess is worse than stopping.
    Berr = 1,
}

/// The core's configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// The page model.
    pub page: PageModel,
    /// The status-register layout.
    pub status: StatusLayout,
    /// The INTM window.
    pub intm: IntmWindow,
    /// An undecoded access.
    pub unmapped: Unmapped,
    /// Cycles per instruction class.
    pub cost: CostModel,
    /// The instruction cache, for time only ([`crate::icache`]); none for [`Config::rev2`], whose suites run on buses
    /// with no wait states. Without it CACLR drops the decoded code, so that a program sees what another master wrote.
    pub icache: ICacheModel,
}

impl Config {
    /// The firmware's machine, the default.
    #[must_use]
    pub const fn lead3() -> Config {
        Config {
            page: PageModel::Lead3Mdp,
            status: StatusLayout::Lead3,
            intm: IntmWindow::Pre22,
            unmapped: Unmapped::Stop,
            cost: CostModel::DEFAULT,
            icache: ICacheModel::Lead3,
        }
    }

    /// The manuals' machine.
    #[must_use]
    pub const fn rev2() -> Config {
        Config {
            page: PageModel::Rev2,
            status: StatusLayout::Rev2,
            intm: IntmWindow::Rev22,
            unmapped: Unmapped::Stop,
            cost: CostModel::DEFAULT,
            icache: ICacheModel::None,
        }
    }
}

impl Default for Config {
    fn default() -> Config {
        Config::lead3()
    }
}
