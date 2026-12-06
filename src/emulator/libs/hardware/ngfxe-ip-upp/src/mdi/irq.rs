// SPDX-License-Identifier: MPL-2.0

//! [`MdiIrq`]: the MCU's two MDI interrupts in LLE mode, raised from what the DSP's MDI code does to its cursors.
//! On the UPP8M they are `0x405` (`HW_D2MInt`, "there is mail") and `0x406` (`HW_M2DInt`, "the DSP took mail").
//!
//! What the DSP does \[C\]: its d2m writer copies a record into the ring at data words `0x60FA…`, then advances its d2m
//! head (word `0x61F6`, the MCU's `+0x3EC`); its m2d reader takes a record from `0x6000…` and advances its m2d tail
//! (`0x61F5`, `+0x3EA`). The MCU waits on `0x405` to drain d2m, and enables `0x406` after a post to learn that the DSP
//! took it. Those are the first layout's cells; the logic reads the cursors where the DSP program's layout puts them
//! ([`MdiIrqConfig::layout`]; the later DSP generation's d2m head is word `0x62F0`, `+0x5E0`).
//!
//! How the silicon raises them is open. The MCU's send path writes no register, so the UPP raises the DSP's side from
//! the cursors (\[D\]; [`super::sm`]). The DSP's writer writes `IIDR5` bit 1 and group 5's masks after its post \[C\],
//! which acknowledges `0x427` (write-1-to-clear) rather than raising anything.
//!
//! The rule \[S\], symmetric with the m2d side and with HLE mode's window: after a run of the DSP that moved its d2m
//! head, `0x405` if mail still waits (the d2m head differs from the MCU's tail); after one that moved its m2d tail,
//! `0x406`. The node brackets each run of agent 1, so a cursor the MCU's `hw_mdi_reset` zeroes between runs is never
//! taken for the DSP's doing. One edge per run is enough: the MCU's handlers drain every record that remains, and a
//! pending source stays pending in the CTSI until acknowledged. Its known-limitations row is `ngfxe-ip-upp::mdi.irq`.
//!
//! It has no clock and adds no due time. Only LLE mode builds it, with its section [`SECTION`]; the runner's IRQ
//! delivery gates it ([`MdiIrqConfig::raise`]).

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::Effects;
use ngfxe_emu_state::Visit;

use crate::mdi;

/// The section's leaf (LLE mode only).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mdi.irq", crate::lle::LLE_STATE_VERSION);

/// The logic's fidelity: the rule \[S\] over the cursors.
pub const FIDELITY: Fidelity = Fidelity {
    device: "mdi.irq",
    rung: Rung::L1,
    target: Rung::L1,
};

/// How the logic raises.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MdiIrqConfig {
    /// Whether it raises at all: the runner's IRQ delivery (the window's `raise_irqs`).
    pub raise: bool,
    /// What it raises: the window's two interrupts (the node's wiring).
    pub nets: mdi::MdiNets,
    /// Where the cursors are: the DSP program's layout, the window's ([`ngfxe_mdi::Layout`]).
    pub layout: ngfxe_mdi::Layout,
}

/// The logic.
#[derive(Visit, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MdiIrq {
    /// Whether it raises.
    #[fact("whether the MDI interrupt logic raises")]
    pub raise: bool,
    /// Runs of the DSP it heard of.
    #[state]
    pub n_runs: u64,
    /// `0x405` raises.
    #[state]
    pub n_d2m: u64,
    /// `0x406` raises.
    #[state]
    pub n_m2d: u64,
    /// What it raises (the node's wiring).
    #[skip(wiring)]
    pub nets: mdi::MdiNets,
    /// Where the cursors are (the DSP program's layout, as the node built the window).
    #[skip(wiring)]
    pub layout: ngfxe_mdi::Layout,
}

impl MdiIrq {
    /// The logic at power-on.
    #[must_use]
    pub const fn new(cfg: MdiIrqConfig) -> MdiIrq {
        MdiIrq {
            raise: cfg.raise,
            n_runs: 0,
            n_d2m: 0,
            n_m2d: 0,
            nets: cfg.nets,
            layout: cfg.layout,
        }
    }

    /// After a run of the DSP in which it moved its m2d tail (`took`) or its d2m head (`posted`), over the API RAM's
    /// bytes `ram`: makes the rule's raises and returns which it made (`0x405`, `0x406`) for the transcript. With IRQ
    /// delivery off each is counted and none is raised.
    pub fn after_dsp(&mut self, took: bool, posted: bool, ram: &[u8], fx: &mut Effects) -> [bool; 2] {
        self.n_runs += 1;
        let mut raised = [false; 2];
        let d2m = self.layout.d2m();
        if posted && !d2m.empty(ram, self.layout.mask()) {
            self.n_d2m += 1;
            if self.raise {
                fx.raise(self.nets.d2m);
                raised[0] = true;
            }
        }
        if took {
            self.n_m2d += 1;
            if self.raise {
                fx.raise(self.nets.m2d);
                raised[1] = true;
            }
        }
        raised
    }

    /// One report line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "mdi.irq    {} run(s) heard; {:#05x} (d2m, the DSP posted) {} raise(s); {:#05x} (m2d, the DSP took) {}{}",
            self.n_runs,
            self.nets.d2m.0,
            self.n_d2m,
            self.nets.m2d.0,
            self.n_m2d,
            if self.raise {
                ""
            } else {
                "  (IRQ delivery off: counted, not raised)"
            }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;
    use ngfxe_emu_core::{BusChange, Ctx, EffectSink, NetId};

    /// The nets a drain applied, in order.
    #[derive(Default)]
    struct Nets(Vec<(u16, bool)>);

    impl EffectSink for Nets {
        fn raise(&mut self, net: NetId) {
            self.0.push((net.0, true));
        }
        fn lower(&mut self, net: NetId) {
            self.0.push((net.0, false));
        }
        fn bus_change(&mut self, _: BusChange) {}
    }

    fn put(ram: &mut [u8], addr: u32, v: u16) {
        ngfxe_mdi::wr16(ram, ngfxe_mdi::MACHINE_MASK, addr, v);
    }

    /// The UPP8M's nets (`ngfxe_node_upp::wiring::MDI`).
    const NETS: mdi::MdiNets = mdi::MdiNets {
        d2m: NetId(0x405),
        m2d: NetId(0x406),
    };

    /// A run that posted raises `0x405` while mail waits; one that took raises `0x406`; a run that did neither raises
    /// nothing; with IRQ delivery off the runs are counted and nothing is raised.
    #[test]
    fn the_dsp_s_posts_and_takes_raise_the_mcu_s_interrupts() {
        let mut ram = vec![0u8; ngfxe_mdi::STORE_BYTES];
        let mut cx = Ctx::new("mdi-irq");
        let mut nets = Nets::default();
        let mut m = MdiIrq::new(MdiIrqConfig {
            raise: true,
            nets: NETS,
            layout: ngfxe_mdi::Layout::RINGS_250_250,
        });
        assert_eq!(m.after_dsp(false, false, &ram, &mut cx.fx), [false, false]);
        put(&mut ram, ngfxe_mdi::D2M_HEAD, 7);
        assert_eq!(m.after_dsp(true, true, &ram, &mut cx.fx), [true, true]);
        cx.drain(&mut nets);
        assert_eq!(nets.0, [(0x405, true), (0x406, true)]);
        assert_eq!((m.n_runs, m.n_d2m, m.n_m2d), (2, 1, 1));
        // the MCU drained everything before the DSP's post was seen: no mail, no 0x405
        put(&mut ram, ngfxe_mdi::D2M_TAIL, 7);
        assert_eq!(m.after_dsp(false, true, &ram, &mut cx.fx), [false, false]);
        assert_eq!(m.n_d2m, 1);
        let mut off = MdiIrq::new(MdiIrqConfig {
            raise: false,
            nets: NETS,
            layout: ngfxe_mdi::Layout::RINGS_250_250,
        });
        put(&mut ram, ngfxe_mdi::D2M_HEAD, 11);
        assert_eq!(off.after_dsp(true, true, &ram, &mut cx.fx), [false, false]);
        let mut none = Nets::default();
        cx.drain(&mut none);
        assert!(none.0.is_empty());
        assert_eq!((off.n_d2m, off.n_m2d), (1, 1), "counted");
    }

    /// In the later layout the mail waits behind the d2m head at `+0x5E0`, the DSP's word `0x62F0`: the first layout's
    /// cells say nothing of it.
    #[test]
    fn the_later_layout_s_post_is_heard_at_its_own_cursors() {
        let later = ngfxe_mdi::Layout::RINGS_250_500;
        let mut ram = vec![0u8; later.store_bytes()];
        let mut cx = Ctx::new("mdi-irq");
        let mut m = MdiIrq::new(MdiIrqConfig {
            raise: true,
            nets: NETS,
            layout: later,
        });
        // the first layout's d2m head moved: no mail where this program keeps its cursors
        ngfxe_mdi::wr16(&mut ram, later.mask(), ngfxe_mdi::D2M_HEAD, 4);
        assert_eq!(m.after_dsp(false, true, &ram, &mut cx.fx), [false, false]);
        ngfxe_mdi::wr16(&mut ram, later.mask(), ngfxe_mdi::WIN_BASE + 0x5E0, 4);
        assert_eq!(m.after_dsp(false, true, &ram, &mut cx.fx), [true, false]);
        let mut nets = Nets::default();
        cx.drain(&mut nets);
        assert_eq!(nets.0, [(0x405, true)]);
        // taken: the MCU's d2m tail, at +0x5E2, caught up
        ngfxe_mdi::wr16(&mut ram, later.mask(), ngfxe_mdi::WIN_BASE + 0x5E2, 4);
        assert_eq!(m.after_dsp(false, true, &ram, &mut cx.fx), [false, false]);
    }
}
