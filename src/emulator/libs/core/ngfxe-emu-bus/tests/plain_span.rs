// SPDX-License-Identifier: MPL-2.0

//! A span's byte loads at once (`Bus::read_plain_span`) held to `Bus::read8` over the same span: two twin machines,
//! one loading byte by byte through the full path, the other through the span read, falling back to byte loads where
//! it declines (as the flash check does). Over every kind of region, the bytes, counters, unmapped windows, device
//! reads, observer calls and machine context match, and the span read serves exactly the plain cases.

use ngfxe_emu_bus::{Backing, Bus, BusObserver, DevId, DeviceSet, Region, Stores, View, kind, widths};
use ngfxe_emu_core::{Access, AccessCtx, Ctx, Effects, NetId, StoreId, Time, ViewId};

/// Devices that answer a read with its offset's low byte and count every call.
#[derive(Default, Debug, PartialEq, Eq)]
struct Devs {
    reads: u32,
    writes: u32,
}

impl DeviceSet for Devs {
    fn read(&mut self, _: DevId, a: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        self.reads += 1;
        a.off & 0xFF
    }
    fn write(&mut self, _: DevId, _: &Access, _: u32, _: &mut Stores, _: &mut Effects) {
        self.writes += 1;
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

/// An observer that counts what it is shown.
#[derive(Default, Debug, PartialEq, Eq)]
struct Seen {
    mmio_reads: u32,
    writes: u32,
}

impl BusObserver for Seen {
    fn mmio_read(&mut self, _: &mut Effects, _: u64, _: &AccessCtx, _: &Region, _: u32, _: u32, _: u8) {
        self.mmio_reads += 1;
    }
    fn write(&mut self, _: &mut Effects, _: u64, _: &AccessCtx, _: &Region, _: u32, _: u32, _: u8) {
        self.writes += 1;
    }
}

const RAM: u32 = 0x0000_0000;
const ROM: u32 = 0x0010_0000;
const FLASH: u32 = 0x0100_0000;
const MMIO: u32 = 0x0600_0000;
const HALF: u32 = 0x0700_0000;
const ALIAS: u32 = 0x0900_0000;
const NOR: u32 = 0x0A00_0000;
const MEMBER: u32 = 0x0B00_0000;
const LENT: u32 = 0x0C00_0000;

/// A machine: every kind of region, an arena's owner and member, a store to lend.
struct Fix {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    devs: Devs,
    obs: Seen,
    lent: StoreId,
}

impl Fix {
    fn new() -> Fix {
        let mut s = Stores::new();
        let pattern = |n: u32, salt: u32| -> Box<[u8]> { (0..n).map(|i| (i.wrapping_mul(7) ^ salt) as u8).collect() };
        let ram = s.add("ram", pattern(0x4000, 1));
        let rom = s.add("rom", pattern(0x2000, 2));
        let flash = s.add("flash", pattern(0x1_0000, 3));
        let half = s.add("half", pattern(0x1000, 4));
        let nor = s.add_zeroed("nor", 0x1_0000);
        let member = s.add_zeroed("member", 0x2000);
        let lent = s.add("lent", pattern(0x1000, 5));
        s.bytes_mut(nor).copy_from_slice(&pattern(0x1_0000, 6));
        s.bytes_mut(member).copy_from_slice(&pattern(0x2000, 7));
        s.make_arena(nor, &[member]).expect("an arena");
        let mut v = View::new(ViewId(0));
        let back = |store| Some(Backing { store, offset: 0 });
        let regions = [
            Region {
                backing: back(ram),
                ..Region::new("ram", RAM, 0x4000, kind::RAM)
            },
            Region {
                backing: back(rom),
                writable: false,
                ..Region::new("rom", ROM, 0x2000, kind::ROM)
            },
            Region {
                backing: back(flash),
                dev: Some(DevId(1)),
                ..Region::new("flash", FLASH, 0x1_0000, kind::FLASH)
            },
            Region {
                dev: Some(DevId(2)),
                ..Region::new("mmio", MMIO, 0x1000, kind::MMIO)
            },
            Region {
                backing: back(half),
                widths: widths::W16 | widths::W32,
                ..Region::new("half", HALF, 0x1000, kind::RAM)
            },
            Region {
                alias_delta: (ROM as i64 - ALIAS as i64) as i32,
                writable: false,
                ..Region::new("alias", ALIAS, 0x2000, kind::ROM)
            },
            Region {
                backing: back(nor),
                writable: false,
                ..Region::new("nor", NOR, 0x1_0000, kind::FLASH)
            },
            Region {
                backing: back(member),
                ..Region::new("member", MEMBER, 0x2000, kind::RAM)
            },
            Region {
                backing: back(lent),
                ..Region::new("lent", LENT, 0x1000, kind::RAM)
            },
        ];
        for r in regions {
            v.add(r, &s).expect("a region");
        }
        Fix {
            views: [v],
            stores: s,
            ctx: Ctx::new("span"),
            devs: Devs::default(),
            obs: Seen::default(),
            lent,
        }
    }

    fn bus(&mut self) -> Bus<'_, Devs, Seen> {
        Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }

    /// `n` bytes from `addr`, load by load through the full path (the flash check's harness context).
    fn loads(&mut self, addr: u32, n: u32) -> Vec<u8> {
        let ac = AccessCtx::harness(Time::ZERO);
        let mut bus = self.bus();
        (0..n).map(|i| bus.read8(&ac, addr.wrapping_add(i))).collect()
    }

    /// The same, through the span read where it serves, else load by load: the bytes, and whether it served.
    fn span(&mut self, addr: u32, n: u32) -> (Vec<u8>, bool) {
        let mut out = vec![0xA5u8; n as usize];
        let served = self.bus().read_plain_span(addr, &mut out);
        if served {
            (out, true)
        } else {
            (self.loads(addr, n), false)
        }
    }

    /// Everything a load may move.
    fn state(&self) -> String {
        let v = &self.views[0];
        format!(
            "{:?} {:?} {:?} {:?} {:?}",
            v.counters(),
            v.unmapped_sites(),
            self.devs,
            self.obs,
            self.ctx
        )
    }
}

/// Each case: the span, and whether the span read serves it.
const CASES: &[(&str, u32, u32, bool)] = &[
    ("RAM, inside", RAM + 0x123, 0x1000, true),
    ("RAM, whole", RAM, 0x4000, true),
    ("ROM", ROM + 1, 0x1FFF, true),
    ("a flash with a device on its writes", FLASH + 0x10, 0x8000, true),
    ("an arena's owner", NOR + 0x40, 0xFF00, true),
    ("an arena's member", MEMBER + 0x7, 0x1FF9, true),
    ("one byte", RAM + 0x3FFF, 1, true),
    ("a device's window: MMIO", MMIO + 0x10, 0x20, false),
    ("a region that refuses bytes", HALF + 0x10, 0x10, false),
    ("an alias", ALIAS + 0x10, 0x100, false),
    ("across a region's end", RAM + 0x3FF0, 0x20, false),
    ("from unmapped space", 0x0500_0000, 0x10, false),
    ("past the decode", 0x0FFF_FFF0, 0x20, false),
    ("empty", RAM + 0x10, 0, false),
];

#[test]
fn a_span_read_is_its_byte_loads() {
    for &(what, addr, n, serves) in CASES {
        let (mut a, mut b) = (Fix::new(), Fix::new());
        let want = a.loads(addr, n);
        let (got, served) = b.span(addr, n);
        assert_eq!(served, serves, "{what}: served");
        assert_eq!(got, want, "{what}: the bytes");
        assert_eq!(
            b.state(),
            a.state(),
            "{what}: the counts, the devices, the observer, the context"
        );
    }
}

/// A span read of a lent store (an empty box) reads 0 and counts as the loads do; a run of cases on one machine leaves
/// it as the loads leave theirs.
#[test]
fn a_lent_store_reads_zero_and_cases_add_up() {
    let (mut a, mut b) = (Fix::new(), Fix::new());
    let (la, lb) = (a.lent, b.lent);
    let ka = a.stores.lend(la);
    let kb = b.stores.lend(lb);
    let want = a.loads(LENT + 0x10, 0x100);
    let (got, served) = b.span(LENT + 0x10, 0x100);
    assert!(served);
    assert!(want.iter().all(|&x| x == 0));
    assert_eq!((got, b.state()), (want, a.state()));
    a.stores.put_back(la, ka);
    b.stores.put_back(lb, kb);
    for &(what, addr, n, _) in CASES {
        let want = a.loads(addr, n);
        let (got, _) = b.span(addr, n);
        assert_eq!(got, want, "{what}");
    }
    assert_eq!(b.state(), a.state());
    assert!(b.views[0].counters().n_reads > 0x2_0000);
}
