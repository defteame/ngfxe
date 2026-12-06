// SPDX-License-Identifier: MPL-2.0

//! The MDI's shared-memory state machines (LLE mode): the interrupt source the DSP needs for its first m2d record,
//! raised from the rings' cursors.
//!
//! What the DSP needs \[C\]: its first RET write and its first d2m post need no interrupt. Its first m2d record needs
//! v14: the m2d reader runs only once v14's handler, taken on a CTSI group-5 source-0 interrupt, has compared the m2d
//! head with the tail and set the dispatcher's bit.
//!
//! The source \[D\] is `HW_M2DSMInt`, id 40, the MCU's `0x428`: the m2d ring's shared-memory state machine (the `_SM`
//! variants of the MDI's interrupts in the enumeration). The CTSI numbers `0x419`…`0x428` as group index 4, bits 15…0
//! ([`crate::ctsi`]), so group 4's bit 0 is `0x428` \[C\]. Nokia's names number the groups from 1 for both masters
//! (`CTSIMCUIMSR<g+1>`, `CTSIDSPIMSR<g+1>`, `CTSIIIDR<g+1>`), so the DSP's group 5 is group index 4 \[D, from the
//! names; and v10's handler, which serves group 7, reprograms the general-purpose frame-timing compares whose
//! interrupts, `HW_GenFTCInt*`, ids 59–67, are group index 6's\].
//!
//! The MCU's m2d send path writes no register; it only advances its m2d head in the API RAM. So the UPP raises the
//! DSP's interrupt from the cursors \[D\], by this rule \[S\]: a raise when the m2d head has moved since the last look
//! and differs from the m2d tail. One edge per post is enough: the DSP's reader drains every record that remains, and a
//! pending source stays pending in the CTSI until acknowledged. The MCU's copy of the source stays masked
//! (`hw_mdi_reset` disables `0x428`).
//!
//! `HW_D2MSMInt` (`0x427`, group 5 bit 1) is the d2m twin, the same rule on the d2m ring, declared and off by default
//! \[U: its role; raised only when the DSP side is shown to ask; `hw_mdi_reset` re-enables `0x427` for the MCU on a
//! condition\]. The MCU's `0x405` and `0x406` are [`super::irq`]'s.
//!
//! It has no clock: it looks when the device phase runs. The API RAM is a `notify` region, so a cursor write by either
//! master ends the quiet window and that step's device phase looks (`dev_touched` for the DSP's writes). Only LLE mode
//! builds it, with its section [`SECTION`]; it adds no due time.

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::Effects;
use ngfxe_emu_state::Visit;

use crate::mdi;

/// The section's leaf (LLE mode only).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mdi.sm", crate::lle::LLE_STATE_VERSION);

/// The state machines' fidelity: the cursor comparison, with its edge rule \[S\].
pub const FIDELITY: Fidelity = Fidelity {
    device: "mdi.sm",
    rung: Rung::L1,
    target: Rung::L1,
};

/// Which state machines raise, and what they drive.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MdiSmConfig {
    /// The m2d machine raises on an m2d post (v14's source).
    pub m2d: bool,
    /// The d2m machine raises on a d2m post.
    pub d2m: bool,
    /// What each raises (the node's wiring): on the UPP8M `HW_M2DSMInt` `0x428` (`nets.m2d`) and `HW_D2MSMInt`
    /// `0x427` (`nets.d2m`) \[C\].
    pub nets: mdi::MdiNets,
    /// Where the cursors are: the DSP program's layout, the window's ([`ngfxe_mdi::Layout`]).
    pub layout: ngfxe_mdi::Layout,
}

impl MdiSmConfig {
    /// v14's source on and the d2m twin off, on `nets`, in the first layout.
    #[must_use]
    pub const fn new(nets: mdi::MdiNets) -> MdiSmConfig {
        MdiSmConfig {
            m2d: true,
            d2m: false,
            nets,
            layout: ngfxe_mdi::Layout::RINGS_250_250,
        }
    }

    /// The same machines over the cursors of `layout`.
    #[must_use]
    pub const fn with_layout(self, layout: ngfxe_mdi::Layout) -> MdiSmConfig {
        MdiSmConfig { layout, ..self }
    }
}

/// The state machines.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MdiSm {
    /// Whether the m2d machine raises `0x428`.
    #[fact("whether the m2d state machine raises 0x428")]
    pub m2d_on: bool,
    /// Whether the d2m machine raises `0x427`.
    #[fact("whether the d2m state machine raises 0x427")]
    pub d2m_on: bool,
    /// The m2d head (the MCU's) at the last look.
    #[state]
    pub m2d_head: u16,
    /// The d2m head (the DSP's) at the last look.
    #[state]
    pub d2m_head: u16,
    /// Looks: a process count, not state, since the audit's forced device phases look too and a look that finds
    /// nothing moved must change nothing. It stays out of the run report: it counts the node's device phases, which any
    /// change to their batching moves. The bench's `run` prints it.
    #[skip(transient)]
    pub n_looks: u64,
    /// `0x428` raises.
    #[state]
    pub n_m2d: u64,
    /// `0x427` raises.
    #[state]
    pub n_d2m: u64,
    /// What the two raise (the node's wiring).
    #[skip(wiring)]
    pub nets: mdi::MdiNets,
    /// Where the cursors are (the DSP program's layout, as the node built the window).
    #[skip(wiring)]
    pub layout: ngfxe_mdi::Layout,
}

impl MdiSm {
    /// The machines over the API RAM's bytes `ram`, the cursors as they stand taken as looked at.
    #[must_use]
    pub fn new(cfg: MdiSmConfig, ram: &[u8]) -> MdiSm {
        let (m2d, d2m, k) = (cfg.layout.m2d(), cfg.layout.d2m(), cfg.layout.mask());
        MdiSm {
            m2d_on: cfg.m2d,
            d2m_on: cfg.d2m,
            m2d_head: m2d.head(ram, k),
            d2m_head: d2m.head(ram, k),
            n_looks: 0,
            n_m2d: 0,
            n_d2m: 0,
            nets: cfg.nets,
            layout: cfg.layout,
        }
    }

    /// The device phase's look: a head that moved since the last and differs from its ring's tail raises its source.
    pub fn look(&mut self, ram: &[u8], fx: &mut Effects) {
        self.n_looks += 1;
        let (m2d, d2m, k) = (self.layout.m2d(), self.layout.d2m(), self.layout.mask());
        let (mh, mt) = (m2d.head(ram, k), m2d.tail(ram, k));
        if mh != self.m2d_head {
            self.m2d_head = mh;
            if self.m2d_on && mh != mt {
                self.n_m2d += 1;
                fx.raise(self.nets.m2d);
            }
        }
        let (dh, dt) = (d2m.head(ram, k), d2m.tail(ram, k));
        if dh != self.d2m_head {
            self.d2m_head = dh;
            if self.d2m_on && dh != dt {
                self.n_d2m += 1;
                fx.raise(self.nets.d2m);
            }
        }
    }

    /// The cursors as they stand taken as looked at (after the MCU's `hw_mdi_reset` or a UPP reset zeroed them).
    pub fn resync(&mut self, ram: &[u8]) {
        let k = self.layout.mask();
        self.m2d_head = self.layout.m2d().head(ram, k);
        self.d2m_head = self.layout.d2m().head(ram, k);
    }

    /// One report line: the raises, not the looks ([`MdiSm::n_looks`]).
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mdi.sm     {:#05x} (m2d, v14's source) {} raise(s){}; {:#05x} (d2m) {}",
            self.nets.m2d.0,
            self.n_m2d,
            if self.m2d_on { "" } else { " (off)" },
            self.nets.d2m.0,
            if self.d2m_on {
                alloc::format!("{} raise(s)", self.n_d2m)
            } else {
                alloc::string::String::from("off")
            }
        )
    }
}
