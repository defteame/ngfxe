// SPDX-License-Identifier: MPL-2.0

//! Two masters and two orders over one store: a big-endian and a little-endian processor each map the same RAM through
//! a view of its own order. Each reads the other's writes in its own lanes; neither swizzles an address; each view
//! counts its own accesses; and either view's `space` section saves the same RAM bytes.

use ngfxe_device_bench::NoDevices;
use ngfxe_emu_bus::{
    Backing, Be32, Bus, DecodeGeometry, Le, NoObserver, Order, Region, SpaceState, Stores, View, kind,
};
use ngfxe_emu_core::{AccessAttrs, AccessCtx, AddrSpace, Ctx, MasterId, Origin, Time, ViewId, Width};

const RAM: u32 = 0x0300_0000;
const RAM_SIZE: u32 = 0x1000;
/// The little-endian master maps the same RAM at an address of its own.
const RAM_LE: u32 = 0x0A00_0000;

/// One store with a big-endian and a little-endian view, each in its own slice (a bus reaches views of one order).
struct Pair {
    be: [View<Be32>; 1],
    le: [View<Le>; 1],
    stores: Stores,
    ram: Backing,
    ctx: Ctx,
    devs: NoDevices,
    obs: NoObserver,
}

fn pair() -> Pair {
    let mut stores = Stores::new();
    let ram = Backing {
        store: stores.add_zeroed("shared", RAM_SIZE as usize),
        offset: 0,
    };
    let shared = |base| Region {
        notify: true,
        backing: Some(ram),
        ..Region::new("shared", base, RAM_SIZE, kind::RAM)
    };
    let mut be = View::<Be32>::with_geometry(ViewId(0), AddrSpace::Data, DecodeGeometry::DEFAULT);
    let mut le = View::<Le>::with_geometry(ViewId(1), AddrSpace::Data, DecodeGeometry::DEFAULT);
    be.add(shared(RAM), &stores).unwrap();
    le.add(shared(RAM_LE), &stores).unwrap();
    Pair {
        be: [be],
        le: [le],
        stores,
        ram,
        ctx: Ctx::new("two-orders"),
        devs: NoDevices,
        obs: NoObserver,
    }
}

impl Pair {
    fn be(&mut self) -> Bus<'_, NoDevices, NoObserver> {
        Bus {
            views: &mut self.be,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
    fn le(&mut self) -> Bus<'_, NoDevices, NoObserver, Le> {
        Bus {
            views: &mut self.le,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
    fn bytes(&self, off: usize, n: usize) -> &[u8] {
        &self.stores.bytes(self.ram.store)[off..off + n]
    }
}

fn master(id: u8) -> AccessCtx {
    AccessCtx {
        master: MasterId(id),
        origin: Origin { pc: 0, lr: 0, mode: 0 },
        attrs: AccessAttrs::CPU,
        time: Time(0),
    }
}

#[test]
fn each_master_reads_the_other_s_bytes_in_its_own_lanes() {
    let mut p = pair();
    let (b, l) = (master(0), master(1));
    assert_eq!((p.be[0].order(), p.le[0].order()), (Order::Be32, Order::Le));
    // the big-endian master writes a word: its most significant byte first in the store
    p.be().write32(&b, RAM + 0x100, 0x1122_3344);
    assert_eq!(p.bytes(0x100, 4), &[0x11, 0x22, 0x33, 0x44]);
    // the little-endian master reads the same bytes in its own order
    assert_eq!(p.le().read32(&l, RAM_LE + 0x100), 0x4433_2211);
    assert_eq!(p.le().read16(&l, RAM_LE + 0x100), 0x2211);
    assert_eq!(p.le().read16(&l, RAM_LE + 0x102), 0x4433);
    // a byte is a byte in either order: no address is swizzled
    for k in 0..4 {
        let (x, y) = (p.be().read8(&b, RAM + 0x100 + k), p.le().read8(&l, RAM_LE + 0x100 + k));
        let s = p.bytes(0x100 + k as usize, 1)[0];
        assert_eq!((x, y), (s, s), "byte +{k}");
    }
    // the little-endian master writes a halfword and a word: least significant byte first
    p.le().write16(&l, RAM_LE + 0x104, 0xBEEF);
    p.le().write32(&l, RAM_LE + 0x108, 0x0102_0304);
    assert_eq!(p.bytes(0x104, 2), &[0xEF, 0xBE]);
    assert_eq!(p.bytes(0x108, 4), &[0x04, 0x03, 0x02, 0x01]);
    assert_eq!(p.be().read16(&b, RAM + 0x104), 0xEFBE);
    assert_eq!(p.be().read32(&b, RAM + 0x108), 0x0403_0201);
    assert_eq!(p.le().read16(&l, RAM_LE + 0x104), 0xBEEF);
    // each view counts its own accesses
    let (bc, lc) = (*p.be[0].counters(), *p.le[0].counters());
    assert_eq!((bc.n_reads, bc.n_writes), (6, 1));
    assert_eq!((lc.n_reads, lc.n_writes), (8, 2));
}

/// Each view's plain path answers as its full path, in its own order; a store into the shared region (it notifies)
/// takes the full path in either order.
#[test]
fn each_view_s_plain_path_is_its_full_path() {
    let mut p = pair();
    let (b, l) = (master(0), master(1));
    p.stores.bytes_mut(p.ram.store)[0x200..0x204].copy_from_slice(&[0xA1, 0xB2, 0xC3, 0xD4]);
    for (w, at, be, le) in [
        (Width::W32, 0, 0xA1B2_C3D4, 0xD4C3_B2A1),
        (Width::W16, 2, 0xC3D4, 0xD4C3),
        (Width::W8, 1, 0xB2, 0xB2),
    ] {
        let (pb, pl) = (
            p.be[0].read_plain(&p.stores, RAM + 0x200 + at, w),
            p.le[0].read_plain(&p.stores, RAM_LE + 0x200 + at, w),
        );
        let (fb, fl) = match w {
            Width::W8 => (
                u32::from(p.be().read8(&b, RAM + 0x200 + at)),
                u32::from(p.le().read8(&l, RAM_LE + 0x200 + at)),
            ),
            Width::W16 => (
                u32::from(p.be().read16(&b, RAM + 0x200 + at)),
                u32::from(p.le().read16(&l, RAM_LE + 0x200 + at)),
            ),
            Width::W32 => (
                p.be().read32(&b, RAM + 0x200 + at),
                p.le().read32(&l, RAM_LE + 0x200 + at),
            ),
        };
        assert_eq!((pb, pl), (Some(be), Some(le)), "{w:?}: the plain path");
        assert_eq!((fb, fl), (be, le), "{w:?}: the full path");
    }
    assert!(
        !p.be[0].write_plain(&mut p.stores, RAM + 0x200, Width::W32, 1),
        "a notify region's store"
    );
    assert!(!p.le[0].write_plain(&mut p.stores, RAM_LE + 0x200, Width::W32, 1));
    assert_eq!(p.bytes(0x200, 4), &[0xA1, 0xB2, 0xC3, 0xD4], "nothing written");
}

/// Either view's saved `space` section holds the store's bytes as they are, whatever the view's order.
#[test]
fn the_space_section_holds_the_store_s_bytes_in_either_order() {
    let mut p = pair();
    let (b, l) = (master(0), master(1));
    p.be().write32(&b, RAM, 0xCAFE_F00D);
    p.le().write32(&l, RAM_LE + 4, 0xCAFE_F00D);
    let ram = p.ram.store;
    let be = ngfxe_emu_state::save(
        "space",
        &mut SpaceState {
            view: &mut p.be[0],
            stores: &mut p.stores,
        },
    )
    .unwrap();
    let le = ngfxe_emu_state::save(
        "space",
        &mut SpaceState {
            view: &mut p.le[0],
            stores: &mut p.stores,
        },
    )
    .unwrap();
    let image = p.stores.bytes(ram).to_vec();
    assert_eq!(&image[..8], &[0xCA, 0xFE, 0xF0, 0x0D, 0x0D, 0xF0, 0xFE, 0xCA]);
    let at = |s: &[u8]| s.windows(image.len()).position(|w| w == image.as_slice());
    assert!(
        at(&be).is_some() && at(&be) == at(&le),
        "the same RAM bytes at the same place"
    );
}
