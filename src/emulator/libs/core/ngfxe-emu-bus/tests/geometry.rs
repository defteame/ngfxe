// SPDX-License-Identifier: MPL-2.0

//! Each view's capacities ([`DecodeGeometry`]): how many regions it holds and where its decode ends, named by its node
//! and enforced where a region is added. A view of 69 regions is a little-endian MCU's map on its oldest software; the
//! DMA master's view sees the processor's on-chip memory `0x04000000` higher, up to `0x102FFFFF`, past a default
//! view's 256 MiB.

use ngfxe_device_bench::NoDevices;
use ngfxe_emu_bus::{
    AddError, Backing, Bus, DECODE_SPAN, DecodeGeometry, Le, MAX_REGIONS, MasterPort, NoObserver, Region, Stores, View,
    kind,
};
use ngfxe_emu_core::{AccessAttrs, AccessCtx, AddrSpace, Ctx, MasterId, Origin, Time, ViewId};

/// A region of 256 bytes at `base`, nothing behind it.
fn small(base: u32) -> Region {
    Region::new("r", base, 0x100, kind::RAM)
}

#[test]
fn the_default_geometry_is_every_view_s_before_geometries() {
    assert_eq!(DecodeGeometry::DEFAULT, DecodeGeometry::default());
    assert_eq!(
        (DecodeGeometry::DEFAULT.regions(), DecodeGeometry::DEFAULT.limit()),
        (64, 0x1000_0000)
    );
    let stores = Stores::new();
    let mut v = View::new(ViewId(0));
    assert_eq!(v.geometry(), DecodeGeometry::DEFAULT);
    assert_eq!(
        View::with_space(ViewId(1), AddrSpace::Io).geometry(),
        DecodeGeometry::DEFAULT
    );
    for i in 0..64 {
        v.add(small(0x0B00_0000 + i * 0x100), &stores)
            .expect("within the capacity");
    }
    assert_eq!(v.add(small(0x0C00_0000), &stores), Err(AddError::Full));
    let mut w = View::new(ViewId(0));
    assert_eq!(
        w.add(Region::new("past", 0x0FFF_FF00, 0x200, kind::RAM), &stores),
        Err(AddError::OutOfRange),
        "past 256 MiB"
    );
    assert_eq!(
        w.add(Region::new("last", 0x0FFF_FF00, 0x100, kind::RAM), &stores),
        Ok(0),
        "up to it"
    );
}

#[test]
fn a_view_holds_its_own_capacity() {
    let stores = Stores::new();
    let g = DecodeGeometry::new(69, 0x1000_0000).expect("a geometry");
    let mut v = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, g);
    assert_eq!((v.geometry(), v.space()), (g, AddrSpace::Data));
    for i in 0..69 {
        v.add(small(0x0C30_0000 + i * 0x100), &stores)
            .expect("within the capacity");
    }
    assert_eq!(v.regions().len(), 69);
    assert_eq!(v.add(small(0x0C40_0000), &stores), Err(AddError::Full), "the 70th");
    // every one of them found where it lies, the last too
    assert_eq!(v.region_at(0x0C30_0000 + 68 * 0x100 + 0xFF), Some(68));
    // the table's ceiling, whole
    let top = DecodeGeometry::new(MAX_REGIONS, DECODE_SPAN).expect("the ceilings");
    let mut v = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, top);
    for i in 0..MAX_REGIONS as u32 {
        v.add(small(0x1F00_0000 + i * 0x100), &stores)
            .expect("within the ceiling");
    }
    assert_eq!(v.add(small(0x1FF0_0000), &stores), Err(AddError::Full));
    assert_eq!(v.region_at(0x1F00_0000 + 127 * 0x100), Some(127));
}

#[test]
fn a_geometry_past_the_ceilings_is_none() {
    assert_eq!(DecodeGeometry::new(0, 0x1000_0000), None, "no region");
    assert_eq!(
        DecodeGeometry::new(MAX_REGIONS + 1, 0x1000_0000),
        None,
        "past the table"
    );
    assert_eq!(DecodeGeometry::new(64, 0), None, "an empty decode");
    assert_eq!(DecodeGeometry::new(64, DECODE_SPAN + 1), None, "past the page index");
    assert!(DecodeGeometry::new(MAX_REGIONS, DECODE_SPAN).is_some());
    assert_eq!((MAX_REGIONS, DECODE_SPAN), (128, 0x2000_0000));
}

/// A little-endian processor's view (0) and its DMA master's (1): the on-chip memory at `0x0C100000` in the one and
/// `0x04000000` higher in the other, whose decode runs to `0x10300000`.
struct Chip {
    views: [View<Le>; 2],
    stores: Stores,
    ctx: Ctx,
    devs: NoDevices,
    obs: NoObserver,
    ram: Backing,
}

const OCM: u32 = 0x0C10_0000;
const OCM_SIZE: u32 = 0x1_0000;
const DMA_OFFSET: u32 = 0x0400_0000;
const DMA_LIMIT: u64 = 0x1030_0000;
const DMA: MasterId = MasterId(5);

fn chip() -> Chip {
    let mut stores = Stores::new();
    let ram = Backing {
        store: stores.add_zeroed("ocm", OCM_SIZE as usize),
        offset: 0,
    };
    let top = stores.add_zeroed("top", 0x1_0000);
    let mut cpu = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, DecodeGeometry::DEFAULT);
    let dma_geometry = DecodeGeometry::new(64, DMA_LIMIT).expect("a geometry");
    let mut dma = View::<Le>::with_geometry(ViewId(1), AddrSpace::Data, dma_geometry);
    let ocm = |base| Region {
        backing: Some(ram),
        ..Region::new("ocm", base, OCM_SIZE, kind::RAM)
    };
    cpu.add(ocm(OCM), &stores).expect("the processor's");
    dma.add(ocm(OCM + DMA_OFFSET), &stores)
        .expect("the DMA's, past 256 MiB");
    // the last 64 KiB below the DMA's limit: its view holds it, a default view does not
    let last = Region {
        backing: Some(Backing { store: top, offset: 0 }),
        ..Region::new("top", 0x102F_0000, 0x1_0000, kind::RAM)
    };
    assert_eq!(cpu.add(last, &stores), Err(AddError::OutOfRange));
    assert_eq!(dma.add(last, &stores), Ok(1));
    assert_eq!(
        dma.add(Region::new("past", 0x1030_0000, 0x100, kind::RAM), &stores),
        Err(AddError::OutOfRange),
        "past its own limit"
    );
    Chip {
        views: [cpu, dma],
        stores,
        ctx: Ctx::new("geometry"),
        devs: NoDevices,
        obs: NoObserver,
        ram,
    }
}

impl Chip {
    fn bus(&mut self, view: usize) -> Bus<'_, NoDevices, NoObserver, Le> {
        Bus {
            views: &mut self.views,
            view,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
}

fn dma_ac() -> AccessCtx {
    AccessCtx {
        master: DMA,
        origin: Origin { pc: 0, lr: 0, mode: 0 },
        attrs: AccessAttrs::DMA,
        time: Time(0),
    }
}

#[test]
fn a_dma_master_sees_on_chip_memory_higher_in_its_own_view() {
    let mut c = chip();
    let cpu = AccessCtx {
        attrs: AccessAttrs::CPU,
        ..AccessCtx::harness(Time(0))
    };
    {
        let mut b = c.bus(1);
        let mut port = MasterPort {
            bus: &mut b,
            ac: dma_ac(),
        };
        port.write32(OCM + DMA_OFFSET + 0x2000, 0x1122_3344);
        port.write16(0x102F_FFFE, 0xBEEF);
        assert_eq!(port.read16(0x102F_FFFE), 0xBEEF, "its last halfword");
        assert_eq!(port.read32(OCM + DMA_OFFSET + 0x2000), 0x1122_3344);
        // at its limit: nothing decodes
        assert_eq!(port.read32(0x1030_0000), 0);
    }
    assert_eq!(c.bus(0).read32(&cpu, OCM + 0x2000), 0x1122_3344, "the one store");
    assert_eq!(
        &c.stores.bytes(c.ram.store)[0x2000..0x2004],
        &[0x44, 0x33, 0x22, 0x11],
        "laid little-endian"
    );
    // the processor's own view decodes nothing there: its accesses past 256 MiB fault in its view
    let _ = c.bus(0).read32(&cpu, OCM + DMA_OFFSET + 0x2000);
    let (cpu_view, dma_view) = (c.views[0].counters(), c.views[1].counters());
    assert_eq!(
        (cpu_view.n_reads, cpu_view.n_unmapped),
        (1, 1),
        "the processor's: one read, one fault"
    );
    assert_eq!(
        (dma_view.n_reads, dma_view.n_writes, dma_view.n_unmapped),
        (2, 2, 1),
        "the DMA's: its own accesses, its fault at its limit"
    );
    assert_eq!(c.views[1].unmapped_sites().0[0].window, 0x1030_0000);
    assert_eq!(c.views[1].region_at(0x102F_FFFF), Some(1));
    assert_eq!(c.views[1].region_at(0x1030_0000), None);
}
