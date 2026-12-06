// SPDX-License-Identifier: MPL-2.0

//! The MDI: the MCU↔DSP mailbox in the API RAM at `0x05000000`. The block is the API RAM's store and `notify` region
//! ([`store_of`], [`region_of`]), the window ([`MdiWin`]) with its two interrupts ([`MdiNets`]), and the section `mdi`
//! (the counters). The geometry, rings, records and their rules are the codec's, `ngfxe_mdi`; this block wraps its
//! [`Window`], laid out as the DSP program's [`Layout`] says ([`MdiConfig::layout`]).
//!
//! In HLE mode the DSP side raises the interrupts (the interrupt back door): 0x406 (`HW_M2DInt`) per record it drains
//! from m2d and 0x405 (`HW_D2MInt`) per record it posts to d2m, at once from its tick, gated by `raise_irqs` (the
//! runner's IRQ delivery). In LLE mode the DSP's own code moves the cursors and logic beside the window raises from
//! them: [`irq`] the MCU's 0x405 and 0x406, [`sm`] the shared-memory state machines' 0x427 and 0x428.

pub mod irq;
pub mod sm;

use ngfxe_emu_bus::{Backing, Region, Stores, kind};
use ngfxe_emu_core::visit::visit_fact;
use ngfxe_emu_core::{Effects, NetId, StoreId};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_mdi::{Counters, Layout, MACHINE_MASK, MdiResult, Ring, WIN_BASE, Window};

/// What the MDI's two interrupts drive: the d2m ring's (the DSP posted) and the m2d ring's (the DSP drained). The node
/// wires them (`ngfxe_node_upp::wiring`); on the UPP8M \[C\] `HW_D2MInt` `0x405` and `HW_M2DInt` `0x406` for the window
/// and [`irq`], `HW_D2MSMInt` `0x427` and `HW_M2DSMInt` `0x428` for [`sm`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct MdiNets {
    /// The d2m ring's interrupt.
    pub d2m: NetId,
    /// The m2d ring's interrupt.
    pub m2d: NetId,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`mdi` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mdi", STATE_VERSION);

/// The API RAM's region over `store` for `layout`: plain RAM at [`WIN_BASE`], [`Layout::api_bytes`] bytes, every
/// width, writable, not executable. It is `notify`: a model polls the DSP's rings on its tick, so a write there ends the
/// run loop's quiet window. It is plain shared RAM on silicon \[C\]; MMIO side effects on the cursor cells would do
/// what the hardware does not.
#[must_use]
pub const fn region_of(layout: &Layout, store: StoreId) -> Region {
    let mut r = Region::new("mdi-win", WIN_BASE, layout.api_bytes, kind::RAM);
    r.notify = true;
    r.backing = Some(Backing { store, offset: 0 });
    r
}

/// The API RAM's zeroed store for `layout`, [`Layout::store_bytes`] bytes, named `mdi-win`.
pub fn store_of(layout: &Layout, stores: &mut Stores) -> StoreId {
    stores.add_zeroed("mdi-win", layout.store_bytes())
}

/// How the node binds the window.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MdiConfig {
    /// Folds a guest address into the backing ([`MACHINE_MASK`] over the machine's 0x800-byte store).
    pub mask: u32,
    /// Whether the window raises its interrupts (the runner's `--irq-deliver`, a build fact).
    pub raise_irqs: bool,
    /// What the d2m arrival and the m2d drain drive (the node's wiring).
    pub nets: MdiNets,
    /// The DSP program's layout of the window ([`Layout`]).
    pub layout: Layout,
}

impl MdiConfig {
    /// The machine's window with IRQ delivery `raise_irqs`, its interrupts on `nets`, in the first layout.
    #[must_use]
    pub const fn machine(raise_irqs: bool, nets: MdiNets) -> MdiConfig {
        MdiConfig {
            mask: MACHINE_MASK,
            raise_irqs,
            nets,
            layout: Layout::RINGS_250_250,
        }
    }

    /// The same window laid out as `layout` says, its fold mask over that layout's store.
    #[must_use]
    pub const fn with_layout(self, layout: Layout) -> MdiConfig {
        MdiConfig {
            mask: layout.mask(),
            layout,
            ..self
        }
    }
}

/// The MDI window: the codec's [`Window`] (the geometry as build facts, the interrupt switch, the counters) and the
/// nets its interrupts drive. The bytes are the API RAM store's, handed to every operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MdiWin {
    /// The rings over the API RAM, the interrupt switch and the counters.
    pub window: Window,
    /// The DSP program's layout the window was built with. Not state: its rings and mask are the section's facts, its
    /// size the region's.
    pub layout: Layout,
    nets: MdiNets,
}

/// A ring's rows in the section: its four cells and its slots, facts.
fn visit_ring(r: &Ring, v: &mut dyn Visitor) {
    v.field("r->base");
    visit_fact(v, &r.base, "a ring's base");
    v.field("r->head_addr");
    visit_fact(v, &r.head_addr, "a ring's head cell");
    v.field("r->tail_addr");
    visit_fact(v, &r.tail_addr, "a ring's tail cell");
    v.field("r->slots");
    visit_fact(v, &r.slots, "a ring's slots");
}

/// The section: the facts, the switch, the counters.
impl Visit for MdiWin {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let w = &mut self.window;
        v.field("w->mask");
        v.fact(u64::from(w.mask), "the window's fold mask");
        visit_ring(&w.m2d, v);
        visit_ring(&w.d2m, v);
        v.field("w->raise_irqs");
        v.fact(
            u64::from(w.raise_irqs),
            "whether the MDI raises interrupts (--no-irq-deliver)",
        );
        let c = &mut w.counters;
        v.field("w->m2d_sent");
        v.u32(&mut c.m2d_sent);
        v.field("w->m2d_drained");
        v.u32(&mut c.m2d_drained);
        v.field("w->d2m_posted");
        v.u32(&mut c.d2m_posted);
        v.field("w->d2m_taken");
        v.u32(&mut c.d2m_taken);
        v.field("w->m2d_full_rejects");
        v.u32(&mut c.m2d_full_rejects);
        v.field("w->oversize_rejects");
        v.u32(&mut c.oversize_rejects);
    }
}

impl MdiWin {
    /// A window bound as `cfg` says, its counters zero.
    #[must_use]
    pub const fn new(cfg: &MdiConfig) -> MdiWin {
        MdiWin {
            window: Window {
                mask: cfg.mask,
                m2d: cfg.layout.m2d(),
                d2m: cfg.layout.d2m(),
                raise_irqs: cfg.raise_irqs,
                counters: Counters::ZERO,
            },
            layout: cfg.layout,
            nets: cfg.nets,
        }
    }

    /// Zero all four cursors (the runner's power-on).
    pub fn reset_cursors(&self, buf: &mut [u8]) {
        self.window.reset_cursors(buf);
    }

    /// The DSP's own two cursors in `buf`: its m2d tail and its d2m head.
    #[must_use]
    pub fn dsp_cursors(&self, buf: &[u8]) -> (u16, u16) {
        self.window.dsp_cursors(buf)
    }

    /// The MCU produces into m2d.
    pub fn m2d_send(&mut self, buf: &mut [u8], msg: &[u8]) -> MdiResult {
        self.window.m2d_send(buf, msg)
    }

    /// The DSP consumes from m2d, raising the m2d interrupt (0x406) per record drained when interrupts are on and `fx`
    /// is given. Returns the result and the bytes copied.
    pub fn m2d_take(&mut self, buf: &mut [u8], dst: &mut [u8], fx: Option<&mut Effects>) -> (MdiResult, usize) {
        let got = self.window.m2d_take(buf, dst);
        if self.window.edge(got.0)
            && let Some(fx) = fx
        {
            fx.raise(self.nets.m2d);
        }
        got
    }

    /// The DSP produces into d2m: the d2m interrupt (0x405) per record posted.
    pub fn d2m_post(&mut self, buf: &mut [u8], msg: &[u8], fx: Option<&mut Effects>) -> MdiResult {
        let rc = self.window.d2m_post(buf, msg);
        if self.window.edge(rc)
            && let Some(fx) = fx
        {
            fx.raise(self.nets.d2m);
        }
        rc
    }

    /// The MCU consumes from d2m; no interrupt. Returns the result and the bytes copied.
    pub fn d2m_take(&mut self, buf: &mut [u8], dst: &mut [u8]) -> (MdiResult, usize) {
        self.window.d2m_take(buf, dst)
    }

    /// The window's report: two lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, buf: &[u8], mut f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        self.window.report(buf, &mut f)
    }
}
