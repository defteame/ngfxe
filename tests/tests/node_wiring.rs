// SPDX-License-Identifier: MPL-2.0

//! IP blocks wired by the node (`docs/architecture/overview.md#repository-rules`): a block takes its output nets,
//! scheduler callback id and DSP from its configuration, filled from the node's wiring table. The UPP node's table is
//! checked against the IP crate's copy. A second table, from the TIKU sketch (`ngfxe_parts::tiku::TIKUEDGE_V1_11`),
//! wires two instances of one block and the 2G body on nets none of the UPP's, which catches a block naming its own.

use ngfxe_device_bench::Recorder;
use ngfxe_emu_bus::{Bus, DevId, Device, DeviceSet, NoObserver, Region, Stores, View, kind, widths, words};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, AddrSpace, CallbackId, Ctx, Effects, FaultPolicy, MasterId, NetId, Origin, Place,
    SectionError, Sections, Time, ViewId,
};
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_ip_upp::accif::{Accif, AccifConfig, AccifNets};
use ngfxe_ip_upp::clock::{MASTER_PER_TICK, SYSCLK_HZ};
use ngfxe_ip_upp::ctsi;
use ngfxe_ip_upp::dspmif::{self, DspMif, DspMifConfig, DspMifLleConfig, DspNets, R1Rule};
use ngfxe_ip_upp::uif::cbus::{self, Cbus, CbusConfig};
use ngfxe_ip_upp::uif::{self, Uif, UifConfig};
use ngfxe_node_upp::wiring;
use ngfxe_parts::tiku::TIKUEDGE_V1_11;

use ngfxe_ip_upp::fixture as ip_fixture;

/// The CBUS clock (the boards' clock graph).
const CBUS_HZ: u32 = 1_000_000;

// --- the UPP node's table and the IP crate's tests -------------------------------------------------------------------

/// The IP crate's copy of the wiring table (feature `fixture`, `wiring`) equals `ngfxe_node_upp::wiring`.
#[test]
fn the_ip_crate_s_tests_wire_the_blocks_as_the_upp_node_does() {
    use ip_fixture::wiring as ip;
    assert_eq!(
        ngfxe_node_upp::TIME_BASE.ticks_per_step(),
        MASTER_PER_TICK,
        "the IP crate's tick is the node's"
    );
    assert_eq!(ip::DSP, ngfxe_node_upp::masters::DSP, "the fixture's DSP is the node's");
    assert_eq!((ip::CB_CBUS, ip::CB_SIMIF), (wiring::CB_CBUS, wiring::CB_SIMIF));
    assert_eq!(ip::ACCIF_NETS, wiring::ACCIF_NETS);
    assert_eq!(
        (ip::BRAIN_DMA_CH0, ip::BRAIN_DMA_CH1),
        (wiring::BRAIN_DMA_CH0, wiring::BRAIN_DMA_CH1)
    );
    assert_eq!(ip::SIMIF_FIQ, wiring::SIMIF_FIQ);
    assert_eq!((ip::UIF_KBD, ip::UIF_CAM), (wiring::UIF_KBD, wiring::UIF_CAM));
    assert_eq!(ip::GENIO_LINES, wiring::GENIO_LINES);
    assert_eq!((ip::MDI, ip::MDI_SM), (wiring::MDI, wiring::MDI_SM));
    assert_eq!(ip::brain(), wiring::brain());
    assert_eq!(ip::accif(SYSCLK_HZ), wiring::accif(SYSCLK_HZ));
    assert_eq!(ip::simif(SYSCLK_HZ), wiring::simif(SYSCLK_HZ));
    assert_eq!(ip::cbus(SYSCLK_HZ, CBUS_HZ), wiring::cbus(SYSCLK_HZ, CBUS_HZ));
    assert_eq!(ip::uif(SYSCLK_HZ, CBUS_HZ), wiring::uif(SYSCLK_HZ, CBUS_HZ));
    assert_eq!(ip::plls(64), wiring::plls(64));
    for raise in [false, true] {
        assert_eq!(ip::mdi(raise), wiring::mdi(raise));
    }
    assert_eq!(ip::mdi_sm(), wiring::mdi_sm());
}

// --- a second node's table: TIKU's sketch --------------------------------------------------------------------------

/// The TIKU sketch's wiring. TIKU's own nets are unread (its IRQ and FIQ controllers are the PDA BRAIN's banks, the
/// CTSI a second tier), so the nets and ids here are this test's, none the UPP's. No second SIM interface: the 6230's
/// MMC host is the PDA block MMC001 (`ngfxe-ip-wd2`).
mod tiku {
    use super::*;

    /// Each DSP's interface page in its RHEA window: DSPMIF at `+0x5500`, DSP I/O port `0x2A80` \[C:fw: Phoenix's
    /// register database, TikuEdge v1.1: `dspmif.DMIFIDR` at `0x0C305500`, its `[ADSP]` twin at `0x0C345500`\].
    pub(super) const DSPMIF_PAGE: u32 = 0x5500;
    /// The two pages' measured addresses (above).
    pub(super) const DSPMIF_MEASURED: [u32; 2] = [0x0C30_5500, 0x0C34_5500];
    /// Each DSP's slot and its agent's bus master, in the die's DSP order (the C-DSP first, the node crate's order)
    /// \[S: the UPP node's `cdsp` keeps its master; the A-DSP the next\].
    pub(super) const SLOTS: [(&str, MasterId); 2] = [("cdsp", MasterId(2)), ("adsp", MasterId(3))];
    /// The 2G body, one body seen through both DSP windows: DSP I/O port `0x4000` of the A-DSP's RHEA window, where the
    /// firmware reaches it (406 code sites at `0x0C348xxx`); its blocks at the UPP8M's internal offsets \[C:fw\].
    pub(super) const BODY_PORT: u32 = 0x4000;
    /// Its measured base.
    pub(super) const BODY_MEASURED: u32 = 0x0C34_8000;
    /// The CBUS master's barrier: the second table's id, not the UPP's `0x10`.
    pub(super) const CB_CBUS: CallbackId = CallbackId(0x20);
    /// The CBUS master's instance (its events' context id): the second table's.
    pub(super) const CBUS_INSTANCE: u16 = 1;
    /// ACCIF's nets: the second table's, none the UPP's (`0x15`–`0x17`, `0x0F`, `0x14`).
    pub(super) const ACCIF_NETS: AccifNets = AccifNets {
        wake: NetId(0x115),
        tx: NetId(0x116),
        rx: NetId(0x117),
        ir_frame_end: NetId(0x10F),
        ir_rx: NetId(0x114),
    };

    /// The UIF at the body, its CBUS master under the second table's id.
    pub(super) const fn uif() -> UifConfig {
        UifConfig {
            cbus: CbusConfig {
                cb: CB_CBUS,
                inst_id: CBUS_INSTANCE,
                bit_ticks: cbus::bit_ticks(SYSCLK_HZ, CBUS_HZ),
                form: cbus::CbusForm::Upp,
            },
            kbd_irq: NetId(0x50D),
            cam_irq: NetId(0x50B),
        }
    }

    /// ACCIF at the body, on the second table's nets.
    pub(super) const fn accif() -> AccifConfig {
        AccifConfig {
            machine_hz: SYSCLK_HZ,
            uart_hz: SYSCLK_HZ as u32,
            nets: ACCIF_NETS,
        }
    }
}

/// The blocks behind the views: the two DSP interfaces (devices 0 and 1) and the body's UIF (device 2), and the nets
/// raised.
struct Blocks {
    dspmif: [DspMif; 2],
    uif: Uif,
    raised: Vec<u16>,
}

impl DeviceSet for Blocks {
    fn read(&mut self, dev: DevId, a: &Access, _: &mut Stores, fx: &mut Effects) -> u32 {
        match dev.0 {
            0 | 1 => Device::read(&mut self.dspmif[usize::from(dev.0)], a, fx),
            _ => Device::read(&mut self.uif, a, fx),
        }
    }
    fn write(&mut self, dev: DevId, a: &Access, v: u32, _: &mut Stores, fx: &mut Effects) {
        match dev.0 {
            0 | 1 => Device::write(&mut self.dspmif[usize::from(dev.0)], a, v, fx),
            _ => Device::write(&mut self.uif, a, v, fx),
        }
    }
    fn raise(&mut self, net: NetId) {
        self.raised.push(net.0);
    }
    fn lower(&mut self, _: NetId) {}
}

/// The MCU's view (0) and each DSP's I/O view (1: the C-DSP's, 2: the A-DSP's), over the blocks.
struct Node {
    views: [View; 3],
    stores: Stores,
    blocks: Blocks,
    ctx: Ctx,
    obs: NoObserver,
}

/// The MCU's bus master.
const MCU: MasterId = MasterId::MCU;

impl Node {
    fn ac(&self, master: MasterId) -> AccessCtx {
        AccessCtx {
            master,
            origin: Origin {
                pc: 0x0000_1E00,
                lr: 0,
                mode: 0,
            },
            attrs: AccessAttrs::CPU,
            time: Time(self.ctx.now * MASTER_PER_TICK),
        }
    }

    fn write16(&mut self, view: usize, master: MasterId, addr: u32, v: u16) {
        let ac = self.ac(master);
        let mut bus = Bus {
            views: &mut self.views,
            view,
            stores: &mut self.stores,
            devs: &mut self.blocks,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        };
        bus.write16(&ac, addr, v);
    }
}

/// Each DSP's interface page from the sketch's DSP table: its RHEA window's MCU base plus the page, the C-DSP first.
fn dspmif_pages() -> Vec<u32> {
    TIKUEDGE_V1_11
        .dsps
        .iter()
        .map(|d| {
            let rhea = d.lead3_megacell().and_then(|m| m.rhea.value());
            rhea.expect("each DSP's RHEA window, measured from the image").mcu_base + tiku::DSPMIF_PAGE
        })
        .collect()
}

/// The sketch's 2G body: the A-DSP's window at DSP I/O port [`tiku::BODY_PORT`].
fn body_base() -> u32 {
    let adsp = TIKUEDGE_V1_11.dsps[1]
        .lead3_megacell()
        .and_then(|m| m.rhea.value())
        .expect("the A-DSP's RHEA window");
    adsp.mcu_base + u32::from(adsp.scale) * tiku::BODY_PORT
}

/// The node as TIKU's tables wire it: two DSPMIF instances at their pages, each with its DSP's master (LLE mode's DSP
/// side) and reached by its DSP's I/O view at the same port; the body's UIF, its CBUS master under the second table's
/// id.
fn tiku_node() -> Node {
    let pages = dspmif_pages();
    let stores = Stores::new();
    let mut views = [
        View::new(ViewId(0)),
        View::with_space(ViewId(1), AddrSpace::Io),
        View::with_space(ViewId(2), AddrSpace::Io),
    ];
    let region = |name, base, size, dev| Region {
        widths: widths::W16,
        dev: Some(DevId(dev)),
        ..Region::new(name, base, size, kind::MMIO)
    };
    views[0]
        .add(region("dspmif.cdsp", pages[0], dspmif::SPAN, 0), &stores)
        .unwrap();
    views[0]
        .add(region("dspmif.adsp", pages[1], dspmif::SPAN, 1), &stores)
        .unwrap();
    let uif_at = body_base() + (uif::BASE - ctsi::BASE);
    views[0].add(region("uif", uif_at, uif::SPAN, 2), &stores).unwrap();
    // each DSP's interface at the same port of its RHEA: byte 2p of its I/O space
    let port = tiku::DSPMIF_PAGE / 2;
    for (k, v) in views[1..].iter_mut().enumerate() {
        v.add(region("dspmif", words::byte_of(port), dspmif::SPAN, k as u16), &stores)
            .unwrap();
    }
    let dspmif = tiku::SLOTS.map(|(_, dsp)| {
        DspMif::with_lle(
            &DspMifConfig { asic_id: 0 },
            &DspMifLleConfig {
                dsp,
                r1_rule: R1Rule::Plain,
            },
        )
    });
    let mut ctx = Ctx::new("tiku-wiring");
    ctx.fx.set_fault_policy(FaultPolicy::Zero);
    Cbus::register(&mut ctx.sched, tiku::CB_CBUS).expect("the second table's barrier registers");
    ctx.now = 1_000;
    Node {
        views,
        stores,
        blocks: Blocks {
            dspmif,
            uif: Uif::new(&tiku::uif()).expect("a bit period"),
            raised: Vec::new(),
        },
        ctx,
        obs: NoObserver,
    }
}

/// The sketch's DSP table lands each DSP's interface on its measured page, as two instances of one block on one view:
/// starting the A-DSP releases it alone, and each DSP reaches its own instance at the same port of its RHEA.
#[test]
fn the_tiku_sketch_s_two_dsp_interfaces_are_two_instances_of_one_block() {
    assert_eq!(TIKUEDGE_V1_11.dsps.len(), tiku::SLOTS.len(), "a DSP interface per DSP");
    assert_eq!(
        dspmif_pages(),
        tiku::DSPMIF_MEASURED,
        "the sketch's windows land on the measured pages"
    );
    let mut n = tiku_node();
    let held = Some(DspNets { hold: true, resets: 0 });
    assert_eq!(n.blocks.dspmif.each_ref().map(DspMif::dsp_nets), [held, held]);
    // the MCU starts the A-DSP
    n.write16(0, MCU, tiku::DSPMIF_MEASURED[1] + dspmif::CTRL1, dspmif::START);
    let [c, a] = n.blocks.dspmif.each_ref().map(|m| m.dsp_nets().map(|x| x.hold));
    assert_eq!(
        (c, a),
        (Some(true), Some(false)),
        "the A-DSP released, the C-DSP still held"
    );
    assert_eq!((n.blocks.dspmif[0].n_starts, n.blocks.dspmif[1].n_starts), (0, 1));
    // each DSP writes CTRL3 through its RHEA at the same port: its instance's DSP side
    for (k, &(slot, dsp)) in tiku::SLOTS.iter().enumerate() {
        n.write16(
            1 + k,
            dsp,
            words::byte_of(tiku::DSPMIF_PAGE / 2) + dspmif::CTRL3,
            0x0001,
        );
        let by_dsp = |m: &DspMif| m.lle.as_deref().map_or(0, |l| l.n_wr[(dspmif::CTRL3 >> 1) as usize]);
        assert_eq!(
            by_dsp(&n.blocks.dspmif[k]),
            1,
            "{slot}: its own instance, its DSP's side"
        );
        assert_eq!(
            by_dsp(&n.blocks.dspmif[1 - k]),
            u64::from(k == 1),
            "{slot}: not the other's"
        );
    }
    // the A-DSP's master on the C-DSP's interface is not the C-DSP: the MCU's side of that instance
    n.write16(0, tiku::SLOTS[1].1, tiku::DSPMIF_MEASURED[0] + dspmif::CTRL3, 0x0002);
    assert_eq!(n.blocks.dspmif[0].n_wr[(dspmif::CTRL3 >> 1) as usize], 1);
    assert!(n.blocks.raised.is_empty(), "DSPMIF drives the DSP's nets, no interrupt");
}

/// The 2G body's blocks raise and post what the second table gives them, never the UPP's: the CBUS master's barrier
/// under its id and instance, ACCIF's wake on its net.
#[test]
fn the_2g_body_s_blocks_raise_and_post_what_the_second_table_gives_them() {
    assert_eq!(
        body_base(),
        tiku::BODY_MEASURED,
        "the sketch's window lands on the measured body"
    );
    let mut n = tiku_node();
    let uif_at = body_base() + (uif::BASE - ctsi::BASE);
    // `hw_cbus_write`'s order, through the MCU's view: the length, then the address with the start bit
    n.write16(0, MCU, uif_at + cbus::CBDLR, cbus::DLR_WRITE | 7);
    n.write16(
        0,
        MCU,
        uif_at + cbus::CBAR,
        (1 << cbus::AR_DEV_SHIFT) | cbus::AR_START_WRITE,
    );
    let events = n.ctx.sched.events();
    assert!(
        events
            .iter()
            .any(|e| e.cb == tiku::CB_CBUS && e.ctx_id == tiku::CBUS_INSTANCE),
        "the barrier under the second table's id and instance: {events:?}"
    );
    assert!(!events.iter().any(|e| e.cb == wiring::CB_CBUS), "never the UPP's");
    // ACCIF: a byte from the host wakes the phone on the second table's net
    let mut acc = Accif::new(&tiku::accif());
    assert_eq!(acc.host_send(&[0x1E]), 1);
    acc.tick(&mut n.ctx.fx, 1_000);
    let mut fab = Recorder::default();
    n.ctx.drain(&mut fab);
    assert_eq!(fab.raised(), [tiku::ACCIF_NETS.wake.0]);
    assert_ne!(tiku::ACCIF_NETS, wiring::ACCIF_NETS);
}

// --- each instance's section ---------------------------------------------------------------------------------------

/// The node's id on the sketch's board, which the layout puts on its sections.
const TIKU: &str = "tiku";

/// The two interfaces' sections as a TIKU node composes them, in the die's DSP order: the C-DSP's with no instance,
/// the A-DSP's under its instance, each copy's DSP side after it. Beside them, each section's `(index in the block
/// array, DSP side?)`.
fn dspmif_sections() -> (Sections, Vec<(usize, bool)>) {
    let mut s = Sections::new();
    let mut which = Vec::new();
    for (k, (slot, _)) in tiku::SLOTS.iter().enumerate() {
        let at = Place::instance(if k == 0 { "" } else { slot });
        s.add_at(at, &dspmif::SECTION).expect("the interface's section");
        s.add_at(at, &dspmif::LLE_SECTION).expect("its DSP side's section");
        which.extend([(k, false), (k, true)]);
    }
    (s, which)
}

/// Each DSP interface saves in two sections, the block's and its DSP side's (`lle`), named from the block's leaf and
/// the second copy's instance (`dspmif.adsp`); only the machine's layout adds the node's id (`tiku.dspmif.adsp`). Each
/// instance's state stays in its own sections; a second copy with no instance is refused, both owners named.
#[test]
fn each_dsp_interface_instance_has_a_section_of_its_own() {
    let (sections, which) = dspmif_sections();
    let local: Vec<&str> = sections.decls().iter().map(|d| d.name.as_str()).collect();
    assert_eq!(local, ["dspmif", "dspmif.lle", "dspmif.adsp", "dspmif.adsp.lle"]);
    // the instance and the sub are fields of each declaration, not read from the names' dots
    let parts: Vec<(&str, &str, &str)> = sections
        .decls()
        .iter()
        .map(|d| (d.parts.leaf, d.parts.instance, d.parts.sub))
        .collect();
    assert_eq!(
        parts,
        [
            ("dspmif", "", ""),
            ("dspmif", "", "lle"),
            ("dspmif", "adsp", ""),
            ("dspmif", "adsp", "lle")
        ]
    );
    // the names in a TIKU phone's snapshot
    let names: Vec<String> = local.iter().map(|l| ngfxe_emu_machine::qualified(TIKU, l)).collect();
    assert_eq!(
        names,
        [
            "tiku.dspmif",
            "tiku.dspmif.lle",
            "tiku.dspmif.adsp",
            "tiku.dspmif.adsp.lle"
        ]
    );
    let mut registry = ngfxe_emu_state::Registry::new();
    for (n, d) in names.iter().zip(sections.decls()) {
        registry.register(n, d.version).expect("no two sections meet on a name");
    }

    // two instances in two states: the A-DSP started and written by its DSP, the C-DSP held
    let mut a = tiku_node();
    a.write16(0, MCU, tiku::DSPMIF_MEASURED[1] + dspmif::CTRL1, dspmif::START);
    a.write16(
        2,
        tiku::SLOTS[1].1,
        words::byte_of(tiku::DSPMIF_PAGE / 2) + dspmif::CTRL3,
        0x0001,
    );
    let visit = |n: &mut Node, i: usize, v: &mut dyn Visitor| {
        let (k, side) = which[i];
        let m = &mut n.blocks.dspmif[k];
        match (side, m.lle.as_deref_mut()) {
            (false, _) => m.visit(v),
            (true, Some(l)) => l.visit(v),
            (true, None) => {}
        }
    };
    let saved = registry
        .save(&mut |i: usize, v: &mut dyn Visitor| visit(&mut a, i, v))
        .expect("the four sections save");
    // the two copies' sections differ where the states do
    let payload: Vec<Vec<u8>> = ngfxe_emu_state::registry::Framing::new(&saved)
        .map(|f| saved[f.expect("a frame").range].to_vec())
        .collect();
    assert_eq!(payload.len(), 4);
    assert_ne!(
        payload[0], payload[2],
        "the started interface's section is not the held one's"
    );
    assert_ne!(payload[1], payload[3], "the DSP sides' neither");
    // ... and restore each into its own instance
    let mut b = tiku_node();
    registry
        .load(&mut |i: usize, v: &mut dyn Visitor| visit(&mut b, i, v), &saved)
        .expect("the four sections load");
    assert_eq!(b.blocks.dspmif, a.blocks.dspmif);
    let hold = |n: &Node| n.blocks.dspmif.each_ref().map(|m| m.dsp_nets().map(|x| x.hold));
    assert_eq!(
        hold(&b),
        [Some(true), Some(false)],
        "the A-DSP released, the C-DSP held"
    );
    assert_eq!((b.blocks.dspmif[0].n_starts, b.blocks.dspmif[1].n_starts), (0, 1));

    // a second copy with no instance: refused
    let mut clash = Sections::new();
    clash.add(&dspmif::SECTION).unwrap();
    let e = clash.add(&dspmif::SECTION).unwrap_err();
    assert_eq!(
        e,
        SectionError::Clash {
            name: ngfxe_emu_core::SectionName::new("dspmif"),
            first: dspmif::SECTION.owner,
            second: dspmif::SECTION.owner,
        }
    );
    assert_eq!(
        e.to_string(),
        "section 'dspmif' is composed twice, by ngfxe_ip_upp::dspmif and by ngfxe_ip_upp::dspmif again -- a second copy \
         of a block takes an instance"
    );
    // with an instance, the second copy gets its own section
    clash.add_at(Place::instance("adsp"), &dspmif::SECTION).unwrap();
    assert_eq!(clash.decls().len(), 2);
}

/// The IP crate's fixture names a block's sections as the UPP node of a one-node board does.
#[test]
fn the_ip_crate_s_tests_name_sections_as_the_upp_node_does() {
    use ip_fixture::wiring as ip;
    let of_record = ngfxe_node_upp::sections::of(true);
    for (leaf, instance) in [
        (ctsi::SECTION, ""),
        (ngfxe_ip_upp::pll::SECTION, "DSPPLL"),
        (ngfxe_ip_upp::pll::SECTION, "MCUPLL"),
        (ngfxe_ip_upp::pll::LLE_SECTION, "ACCPLL"),
        (ngfxe_ip_upp::resetpath::SECTION, ""),
        (dspmif::LLE_SECTION, ""),
    ] {
        assert_eq!(
            ip::section(&leaf, instance),
            of_record.name(Place::instance(instance), &leaf).unwrap().as_str()
        );
    }
    assert_eq!(
        ip::section(&ngfxe_ip_upp::pll::LLE_SECTION, "ACCPLL"),
        "upp.pll.ACCPLL.lle"
    );
}
