// SPDX-License-Identifier: MPL-2.0

//! LLE mode's DSP sides on a bare RHEA bus, with no MCU and no machine ([`BareRig`]).
//!
//! A whole machine, in any `--dsp` mode, is [`crate::rig::Rig`].
//!
//! The blocks sit on the RHEA dual view of one device map (`o = 2p`, as `ngfxe_node_upp::lle::rhea` holds it): the
//! MCU's data space, each block at its MCU base ([`BLOCKS`]), and the DSP's I/O space, each block at `2 × p_base`
//! (`ngfxe_emu_bus::words`). The CTSI has its DSP half attached: the DSP's `0x80xx` ports are its, and its requests
//! reach the core's lines through the node's routes ([`BareRig::dsp_lines`]). A port no block declares (UIF, PUP) logs
//! and latches.
//!
//! Unlike the node's LLE build (`LleDevs` on a whole board):
//!
//! - the megacell DMA's page (`0x1800`, `ngfxe_ip_lead3::dma`) is a latch page like the other three ([`Page::all`]);
//! - there are no MDI state machines (`MdiSm`, `MdiIrq`), codec interface, RF front end or cell;
//! - the clocks are the UPP's defaults, not the board's: the MFI on the UPP's system clocks and the first radio chain's
//!   transmit lead (`Mfi::new`), the DSP domain's formula on [`REF_HZ`] (the node reads the die's `pll_ref_hz`);
//! - TESTIF is LLE mode's own (the node builds it within a board's self-test wiring, `ngfxe_ip_upp::stwire`).

use std::collections::BTreeMap;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Lead3, int_line};
use ngfxe_emu_bus::{Bus, DevId, Device, DeviceSet, NoObserver, Region, Stores, View, kind, widths};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AddrSpace, Ctx, Effects, IrqInputs, MasterId, NetId, Origin, ResetKind, Time,
    ViewId,
};
use ngfxe_ip_lead3::pages::{self, Page};
use ngfxe_ip_lead3::rhea::{self, Rhea};
use ngfxe_ip_upp::accif::{self, Accif};
use ngfxe_ip_upp::cdma::{self, Cdma};
use ngfxe_ip_upp::clock::{MASTER_HZ, MASTER_PER_TICK, SYSCLK_HZ};
use ngfxe_ip_upp::coder::{self, Coder};
use ngfxe_ip_upp::ctsi::{self, Ctsi};
use ngfxe_ip_upp::dspmif::{self, DspMif, DspMifConfig, DspMifLleConfig, R1Rule};
use ngfxe_ip_upp::lead3mmi::{self, Lead3Mmi};
use ngfxe_ip_upp::lle::RHEA_BASE;
use ngfxe_ip_upp::mfi::{self, Mfi};
use ngfxe_ip_upp::pll::{self, Pll, PllLleConfig};
use ngfxe_ip_upp::rxm::{self, Rxm};
use ngfxe_ip_upp::scu::{self, Scu};
use ngfxe_ip_upp::sti::{self, Sti};
use ngfxe_ip_upp::testif::{self, TestIf};
use ngfxe_node_upp::masters::DSP;

use crate::rig;

/// The PLLs' settle, as the board configures it (`ngfxe-node-upp`, 64 node ticks \[S\]).
const SETTLE: u32 = 64;
/// The formula's reference (`ngfxe_desc::PllFormula`'s `ref_hz` on the UPP8M).
pub const REF_HZ: u32 = 13_000_000;

/// The blocks' device ids.
pub mod id {
    use ngfxe_emu_bus::DevId;
    /// The DSP memory interface.
    pub const DSPMIF: DevId = DevId(0);
    /// The megacell's memory-mapped registers.
    pub const LEAD3MMI: DevId = DevId(1);
    /// DSPPLL, MCUPLL, ACCPLL.
    pub const PLL: [DevId; 3] = [DevId(2), DevId(3), DevId(4)];
    /// The reset path.
    pub const STI: DevId = DevId(5);
    /// The test interface.
    pub const TESTIF: DevId = DevId(6);
    /// The accessory interface.
    pub const ACCIF: DevId = DevId(7);
    /// The channel coder.
    pub const CODER: DevId = DevId(8);
    /// The serial control unit.
    pub const SCU: DevId = DevId(9);
    /// The receive modem.
    pub const RXM: DevId = DevId(10);
    /// The modem front-end interface.
    pub const MFI: DevId = DevId(11);
    /// The DSP's DMA.
    pub const CDMA: DevId = DevId(12);
    /// The RHEA bridge.
    pub const RHEA: DevId = DevId(13);
    /// The first of the four private pages' ids (`PAGE0 + n`).
    pub(crate) const PAGE0: u16 = 14;
    /// The CTSI.
    pub const CTSI: DevId = DevId(18);
}

/// Every block with its DSP side (LLE mode's build), named as in [`id`].
pub struct Devs {
    /// DSPMIF.
    pub dspmif: DspMif,
    /// LEAD3MMI.
    pub mmi: Lead3Mmi,
    /// DSPPLL, MCUPLL, ACCPLL.
    pub pll: [Pll; 3],
    /// STI.
    pub sti: Sti,
    /// TESTIF.
    pub testif: TestIf,
    /// ACCIF.
    pub accif: Accif,
    /// CODER.
    pub coder: Coder,
    /// SCU.
    pub scu: Scu,
    /// RxM.
    pub rxm: Rxm,
    /// MFI.
    pub mfi: Mfi,
    /// CDMA.
    pub cdma: Cdma,
    /// The CTSI with its DSP half (`ctsi::dsp`), boxed.
    pub ctsi: Box<Ctsi>,
    /// RHEA.
    pub rhea: Rhea,
    /// The four private pages.
    pub pages: [Page; 4],
    /// Every raise and lower the fabric saw.
    pub nets: Vec<(u16, bool)>,
}

impl Devs {
    /// LLE mode's blocks for the die id `asic_id`.
    pub fn lle(asic_id: u16) -> Devs {
        let params = ngfxe_node_upp::wiring::plls(SETTLE);
        let lle_pll = PllLleConfig {
            dsp: DSP,
            ref_hz: REF_HZ,
        };
        Devs {
            dspmif: DspMif::with_lle(
                &DspMifConfig { asic_id },
                &DspMifLleConfig {
                    dsp: DSP,
                    r1_rule: R1Rule::Plain,
                },
            ),
            mmi: Lead3Mmi::with_lle(DSP),
            pll: [
                Pll::with_lle(&params[0], &lle_pll).unwrap(),
                Pll::with_lle(&params[1], &lle_pll).unwrap(),
                Pll::with_lle(&params[2], &lle_pll).unwrap(),
            ],
            sti: Sti::with_lle(DSP),
            testif: TestIf::with_lle(DSP),
            accif: Accif::with_lle(&ngfxe_node_upp::wiring::accif(SYSCLK_HZ), DSP),
            coder: Coder::new(DSP),
            scu: Scu::new(DSP),
            rxm: Rxm::new(DSP),
            mfi: Mfi::new(DSP),
            cdma: Cdma::new(DSP),
            ctsi: {
                let mut c = Box::new(Ctsi::new());
                c.attach_dsp_half(DSP);
                c
            },
            rhea: Rhea::new(DSP),
            pages: Page::all(DSP),
            nets: Vec::new(),
        }
    }

    fn dev(&mut self, dev: DevId) -> &mut dyn DynDev {
        match dev {
            id::DSPMIF => &mut self.dspmif,
            id::LEAD3MMI => &mut self.mmi,
            DevId(2..=4) => &mut self.pll[usize::from(dev.0 - 2)],
            id::STI => &mut self.sti,
            id::TESTIF => &mut self.testif,
            id::ACCIF => &mut self.accif,
            id::CODER => &mut self.coder,
            id::SCU => &mut self.scu,
            id::RXM => &mut self.rxm,
            id::MFI => &mut self.mfi,
            id::CDMA => &mut self.cdma,
            id::RHEA => &mut self.rhea,
            id::CTSI => &mut *self.ctsi,
            DevId(k) => &mut self.pages[usize::from(k - id::PAGE0)],
        }
    }
}

/// A device through `dyn` (the rig's dispatch; the node's is a `match` with no `dyn`).
trait DynDev {
    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32;
    fn wr(&mut self, a: &Access, v: u32, fx: &mut Effects);
}

impl<D: Device> DynDev for D {
    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.read(a, fx)
    }
    fn wr(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        self.write(a, v, fx);
    }
}

impl DeviceSet for Devs {
    fn read(&mut self, dev: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        self.dev(dev).rd(a, fx)
    }
    fn write(&mut self, dev: DevId, a: &Access, value: u32, _: &mut Stores, fx: &mut Effects) {
        self.dev(dev).wr(a, value, fx);
    }
    fn raise(&mut self, net: NetId) {
        self.nets.push((net.0, true));
    }
    fn lower(&mut self, net: NetId) {
        self.nets.push((net.0, false));
    }
}

/// The blocks' MCU windows: (name, MCU base, size, device), each a window of the node's block table
/// (`ngfxe_node_upp::BLOCKS`; `lle_devices` holds them to it). RxM and SCU each sit in the window the table names for
/// the other (`ngfxe_ip_upp::rxm`).
pub const BLOCKS: [(&str, u32, u32, DevId); 15] = [
    ("RHEA", rhea::MCU_BASE, rhea::SIZE, id::RHEA),
    ("LEAD3MMI", lead3mmi::BASE, lead3mmi::SPAN, id::LEAD3MMI),
    ("DSPPLL", pll::DSPPLL_BASE, pll::WINDOW_BYTES, id::PLL[0]),
    ("MCUPLL", pll::MCUPLL_BASE, pll::WINDOW_BYTES, id::PLL[1]),
    ("ACCPLL", pll::ACCPLL_BASE, pll::WINDOW_BYTES, id::PLL[2]),
    ("DSPMIF", dspmif::BASE, dspmif::SPAN, id::DSPMIF),
    ("STI", sti::STI_BASE, sti::STI_SIZE, id::STI),
    ("TESTIF", testif::BASE, testif::SIZE, id::TESTIF),
    ("CODER", coder::BASE, coder::SIZE, id::CODER),
    ("ACCIF", accif::BASE, accif::SPAN, id::ACCIF),
    ("RxM", rxm::BASE, rxm::SIZE, id::RXM),
    ("SCU", scu::BASE, scu::SIZE, id::SCU),
    ("MFI", mfi::BASE, mfi::SIZE, id::MFI),
    ("CDMA", cdma::BASE, cdma::SIZE, id::CDMA),
    ("CTSI", ctsi::BASE, ctsi::SIZE, id::CTSI),
];

/// A port's log-and-latch record (the ports no block declares).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Latched {
    /// The value last written (the latch).
    pub value: u16,
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
}

/// The bare rig: the two views, the blocks, the context.
pub struct BareRig {
    /// `[the MCU's, the DSP's I/O]`.
    pub views: [View; 2],
    /// The views' stores.
    pub stores: Stores,
    /// The context every access runs in.
    pub cx: Ctx,
    /// The blocks.
    pub d: Devs,
    obs: NoObserver,
    /// The time every access carries.
    pub now: Time,
    /// The ports no block declares.
    pub loose: BTreeMap<u16, Latched>,
    /// The DSP's I/O accesses in order, up to `IO_KEPT`: (port, write, value).
    pub io: Vec<(u16, bool, u16)>,
}

/// How many I/O accesses [`BareRig::io`] keeps.
const IO_KEPT: usize = 4096;

impl BareRig {
    /// The rig for the die id `asic_id`, boxed (too large for a test's frame).
    pub fn new(asic_id: u16) -> Box<BareRig> {
        let stores = Stores::new();
        let mut mcu = View::new(ViewId(0));
        let mut dsp = View::with_space(ViewId(1), AddrSpace::Io);
        for &(name, base, size, dev) in &BLOCKS {
            let r = |b| Region {
                widths: widths::W16,
                dev: Some(dev),
                ..Region::new(name, b, size, kind::MMIO)
            };
            mcu.add(r(base), &stores).unwrap();
            dsp.add(r(base - RHEA_BASE), &stores).unwrap();
        }
        for (k, p) in pages::PAGES.iter().enumerate() {
            let r = Region {
                widths: widths::W16,
                dev: Some(DevId(id::PAGE0 + k as u16)),
                ..Region::new("page", 2 * u32::from(*p), 2 * pages::PAGE_WORDS as u32, kind::MMIO)
            };
            dsp.add(r, &stores).unwrap();
        }
        Box::new(BareRig {
            views: [mcu, dsp],
            stores,
            cx: Ctx::new("lle-rig"),
            d: Devs::lle(asic_id),
            obs: NoObserver,
            now: Time(0),
            loose: BTreeMap::new(),
            io: Vec::new(),
        })
    }

    fn ac(&self, master: MasterId, pc: u32) -> AccessCtx {
        AccessCtx {
            master,
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::CPU,
            time: self.now,
        }
    }

    fn bus(&mut self, view: usize) -> Bus<'_, Devs, NoObserver> {
        Bus {
            views: &mut self.views,
            view,
            stores: &mut self.stores,
            devs: &mut self.d,
            ctx: &mut self.cx,
            obs: &mut self.obs,
        }
    }

    /// The MCU's halfword read at MCU byte `addr`.
    pub fn mcu_read(&mut self, addr: u32) -> u16 {
        let ac = self.ac(MasterId::MCU, 0x0100_0000);
        let v = self.bus(0).read16(&ac, addr);
        let _ = self.cx.fx.take_touched();
        v
    }

    /// The MCU's halfword write at MCU byte `addr`.
    pub fn mcu_write(&mut self, addr: u32, v: u16) {
        let ac = self.ac(MasterId::MCU, 0x0100_0000);
        self.bus(0).write16(&ac, addr, v);
        let _ = self.cx.fx.take_touched();
    }

    /// Whether a block in the DSP's view answers port `port`.
    pub fn mapped(&self, port: u16) -> bool {
        self.views[1].region_at(2 * u32::from(port)).is_some()
    }

    /// The DSP's read of port `port` at `pc`: a block through its view, or the log-and-latch.
    pub fn dsp_read(&mut self, port: u16, pc: u32) -> u16 {
        let v = if self.mapped(port) {
            let ac = self.ac(DSP, pc);
            self.bus(1).read_word(&ac, u32::from(port))
        } else {
            let l = self.loose.entry(port).or_default();
            l.reads += 1;
            l.value
        };
        if self.io.len() < IO_KEPT {
            self.io.push((port, false, v));
        }
        v
    }

    /// The DSP's write of port `port` at `pc`.
    pub fn dsp_write(&mut self, port: u16, v: u16, pc: u32) {
        if self.mapped(port) {
            let ac = self.ac(DSP, pc);
            self.bus(1).write_word(&ac, u32::from(port), v);
        } else {
            let l = self.loose.entry(port).or_default();
            l.writes += 1;
            l.value = v;
        }
        if self.io.len() < IO_KEPT {
            self.io.push((port, true, v));
        }
    }

    /// The diagnostic lines since the last call.
    pub fn lines(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        self.cx.fx.drain_diags(|d| out.push(d.to_string()));
        out
    }

    /// The device phase a node runs after a DSP step, at time `now`: the PLLs' settles, in the chipset's order; the DSP
    /// domain's rate applied to `core` when DSPPLL has locked with a new one. Returns whether the rate changed.
    pub fn settle<B: C55xBus>(&mut self, now: Time, core: &mut Lead3<B>) -> bool {
        self.now = now;
        let tick = now.0 / MASTER_PER_TICK;
        for p in &mut self.d.pll {
            p.tick(tick);
        }
        let Some(d) = self.d.pll[0].dsp_domain(MASTER_HZ) else {
            return false;
        };
        let (num, den) = d.ratio();
        let c = core.clock();
        if (c.num, c.den) == (num, den) {
            return false;
        }
        core.set_rate(num, den);
        true
    }

    /// The Lead3's interrupt lines now: the CTSI's DSP-side requests through the node's routes
    /// (`ngfxe_node_upp::lle::rhea::dsp_lines`, the core's vector-to-line map).
    pub fn dsp_lines(&self) -> IrqInputs {
        ngfxe_node_upp::lle::rhea::dsp_lines(&self.d.ctsi.dsp_requests(), int_line)
    }

    /// The UPP reset of the DSPMIF, the megacell's registers and the PLLs (the node's `upp_reset` order does not matter
    /// to these).
    pub fn upp_reset(&mut self) {
        let k = ResetKind::PowerOn;
        Device::reset(&mut self.d.dspmif, k, &mut self.cx);
        Device::reset(&mut self.d.mmi, k, &mut self.cx);
        for p in &mut self.d.pll {
            Device::reset(p, k, &mut self.cx);
        }
    }
}

/// A Lead3's bus over the rig: program and data from `mem`, I/O through the DSP's view. It owns the rig, so the core's
/// type has no borrowed lifetime.
pub struct DspBus {
    /// Program and data.
    pub mem: BareBus,
    /// Where the MDI lies in the DSP's data words, as the die's program lays it out.
    pub mdi: MdiWords,
    /// The bare rig (the RHEA bus).
    pub rig: Box<BareRig>,
    /// The DSP's reads of the MDI's four cursors (from `mdi.cursors`).
    pub cursor_reads: [u64; 4],
}

/// The MDI's cursors in the DSP's data space (m2d head, m2d tail, d2m head, d2m tail) in the first layout; [`MdiWords`]
/// holds a die's own.
pub const CURSORS: u32 = 0x61F4;
/// The m2d ring's first element (the DSP's data word): the API RAM's first word ([`crate::lead3::API_RAM`]), in every
/// layout.
pub const M2D_RING: u32 = *crate::lead3::API_RAM.start();

/// Where the MDI lies in the DSP's data words for a layout (`ngfxe_mdi::Layout`): the API RAM from [`M2D_RING`], the
/// m2d ring first, the d2m ring after it, then the cursors. The first layout's are at `0x6000`, `0x60FA` and `0x61F4`
/// ([`CURSORS`]), its API RAM `0x3F8` words (`0x6000`–`0x63F7`).
#[derive(Clone, Copy, Debug)]
pub struct MdiWords {
    /// The layout.
    pub layout: ngfxe_mdi::Layout,
    /// The m2d ring's first element.
    pub m2d: u32,
    /// The d2m ring's first element.
    pub d2m: u32,
    /// The four cursors' first word: m2d head, m2d tail, d2m head, d2m tail.
    pub cursors: u32,
    /// The API RAM's words.
    pub words: u32,
}

impl MdiWords {
    /// The words of `layout`.
    #[must_use]
    pub fn of(layout: ngfxe_mdi::Layout) -> MdiWords {
        MdiWords {
            layout,
            m2d: M2D_RING,
            d2m: M2D_RING + u32::from(layout.m2d_slots),
            cursors: M2D_RING + (layout.cursors - ngfxe_mdi::WIN_BASE) / 2,
            words: layout.api_bytes / 2,
        }
    }

    /// The words the die's DSP program lays the MDI out at: what it asks (the session's rule, [`rig::asks`]), the first
    /// layout where it asks none.
    #[must_use]
    fn of_die(nor: &[u8]) -> MdiWords {
        MdiWords::of(rig::asks(nor, true).map_or(ngfxe_mdi::Layout::RINGS_250_250, |a| rig::layout_of(&a)))
    }
}

impl DspBus {
    /// The bus over the die's DSP layout (the top bank whole where its program asks it, `crate::lead3::die_bus`; the
    /// MDI where it lays it out) and a fresh rig.
    pub fn die(build: &str, nor: &[u8], asic_id: u16) -> DspBus {
        DspBus {
            mem: crate::lead3::die_bus(build, nor),
            mdi: MdiWords::of_die(nor),
            rig: BareRig::new(asic_id),
            cursor_reads: [0; 4],
        }
    }

    /// The DSP's data word `w` (0 where nothing maps it).
    pub fn word(&self, w: u32) -> u16 {
        self.mem.word(w).unwrap_or(0)
    }

    /// Stores data word `w` in the shared API RAM, as the MCU would.
    pub fn put(&mut self, w: u32, v: u16) {
        self.mem.load(w << 1, &v.to_be_bytes());
    }

    /// The API RAM as the MCU's bytes see it (`ngfxe_ip_upp::mdi`'s store: word `0x6000 + w` at bytes `2w` and
    /// `2w + 1`).
    pub fn api_ram(&self) -> Vec<u8> {
        let mut b = vec![0u8; ngfxe_mdi::STORE_BYTES.max(2 * self.mdi.words as usize)];
        for w in 0..self.mdi.words {
            let v = self.word(self.mdi.m2d + w).to_be_bytes();
            b[(2 * w) as usize] = v[0];
            b[(2 * w + 1) as usize] = v[1];
        }
        b
    }
}

impl C55xBus for DspBus {
    fn vector_return(&self) -> ngfxe_cpu_c55x::VectorReturn {
        self.mem.vector_return()
    }
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.mem.fetch(addr, buf)
    }
    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        let cursors = self.mdi.cursors;
        if (cursors..cursors + 4).contains(&word) {
            self.cursor_reads[(word - cursors) as usize] += 1;
        }
        self.mem.read(word, at)
    }
    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.mem.write(word, value, at)
    }
    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        Ok(self.rig.dsp_read(port, at.pc))
    }
    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.rig.dsp_write(port, value, at.pc);
        Ok(())
    }
}

impl ngfxe_emu_core::StepCrossing for DspBus {}
