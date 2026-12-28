// SPDX-License-Identifier: MPL-2.0

//! Every registered board's views decode as they did when the page index ended at 512 MiB. A view's region list is in
//! the sections that save it (the bus's `space`, the DSPs' `lead3.space`, `lead3.mem` and `lead3.io` begin with it),
//! so each board's blank machine (`ngfxe_assembly::blank_machine`) is saved and every such list is read back. For each
//! list: no region reaches 512 MiB, so the old bound cut none; a view laid from it over the whole 32-bit space finds,
//! at every region's edges, just below and above 512 MiB and at the top of the space, what a scan of the list under the
//! old bound finds; and its accesses there count as the old bound's did, a fault and its 64 KiB window for each address
//! at or above 512 MiB. A blank UPP machine holds its MCU's view (its DSPs' views come with the LLE, their geometry
//! the MCU's, below 256 MiB); a TIKU or WD2 machine its MCU's and each DSP's memory and I/O views. Of a board of
//! several nodes the step node's views are read: the nodes that run beside one are younger than the old bound. It reads
//! no firmware, so it runs in every tier.

use ngfxe_catalogue::CATALOGUE;
use ngfxe_emu_bus::{
    Bus, DECODE_SPAN, DecodeGeometry, DevId, DeviceSet, Le, MAX_REGIONS, NoObserver, Region, Stores, View, kind,
};
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AddrSpace, Ctx, Effects, NetId, RegionKind, Time, ViewId};
use ngfxe_emu_state::Framing;

/// Where the page index ended before it spanned the whole space.
const OLD_SPAN: u32 = 0x2000_0000;

/// Devices that answer 0: the accesses this test makes fault before any device.
struct Quiet;

impl DeviceSet for Quiet {
    fn read(&mut self, _: DevId, _: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        0
    }
    fn write(&mut self, _: DevId, _: &Access, _: u32, _: &mut Stores, _: &mut Effects) {}
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

/// A cursor over a section's payload.
struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let s = &self.b[self.at..self.at + n];
        self.at += n;
        s
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take(8).try_into().expect("eight bytes"))
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
}

/// The region list a `space` visit writes first (`ngfxe_emu_bus::SpaceState`): the count, then each region's base,
/// size, kind, widths, executability, writability, wait states, alias delta and RAM flag (its bytes after it).
fn region_list(payload: &[u8]) -> Vec<(u32, u32, u8)> {
    let mut c = Cursor { b: payload, at: 0 };
    let n = c.u64();
    (0..n)
        .map(|_| {
            let base = u32::try_from(c.u64()).expect("a base");
            let size = u32::try_from(c.u64()).expect("a size");
            let kind = c.u8();
            let _widths = c.u64();
            let _exec = c.u64();
            let _writable = c.u8();
            let _ws = c.take(4);
            let _alias = c.u64();
            if c.u8() != 0 {
                c.take(size as usize);
            }
            (base, size, kind)
        })
        .collect()
}

/// Whether a section's payload begins with a view's region list.
fn is_space(name: &str) -> bool {
    ["space", "lead3.mem", "lead3.io"].iter().any(|s| name.ends_with(s))
}

#[test]
fn every_board_s_views_decode_as_under_the_old_bound() {
    let mut lists = 0;
    for b in CATALOGUE.boards() {
        let (mut m, _) = ngfxe_assembly::blank_machine(b.id).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
        let buf = m.save().unwrap_or_else(|e| panic!("board {}: {}", b.id, e.why));
        let mut found = 0;
        for s in Framing::new(&buf) {
            let s = s.unwrap_or_else(|e| panic!("board {}: {}", b.id, e.why));
            let name = s.name_lossy();
            let of = |id: &str| name.strip_prefix(id).is_some_and(|rest| rest.starts_with('.'));
            let beside = b.nodes.iter().any(|n| n.id != b.step_node.id && of(n.id));
            if !is_space(&name) || beside {
                continue;
            }
            let list = region_list(&buf[s.range.clone()]);
            check(&format!("{} {name}", b.id), &list);
            found += 1;
        }
        assert!(found >= 1, "board {}: a view's section", b.id);
        lists += found;
    }
    assert!(lists >= 4, "the views read: {lists}");
}

/// One view's list: laid over the whole space, against a scan under the old bound.
fn check(what: &str, list: &[(u32, u32, u8)]) {
    for &(base, size, _) in list {
        assert!(
            u64::from(base) + u64::from(size) <= u64::from(OLD_SPAN),
            "{what}: a region at {base:#010x} reaches 512 MiB"
        );
    }
    let stores = Stores::new();
    let geometry = DecodeGeometry::new(MAX_REGIONS, DECODE_SPAN).expect("the whole space");
    let mut v = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, geometry);
    for &(base, size, k) in list {
        // its decode, without its wiring: an MMIO region keeps a device, every other kind is laid as it was saved
        let r = Region {
            dev: (RegionKind(k) == kind::MMIO).then_some(DevId(0)),
            ..Region::new("r", base, size, RegionKind(k))
        };
        v.add(r, &stores).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    }
    let old = |a: u32| -> Option<u8> {
        if a >= OLD_SPAN {
            return None;
        }
        list.iter()
            .position(|&(base, size, _)| a.wrapping_sub(base) < size)
            .map(|i| i as u8)
    };
    let mut probes: Vec<u32> = vec![
        OLD_SPAN - 4,
        OLD_SPAN - 1,
        OLD_SPAN,
        OLD_SPAN + 4,
        0x2001_0000,
        0x8000_0000,
        0xFFFF_0000,
        0xFFFF_FFFC,
    ];
    for &(base, size, _) in list {
        probes.extend([base, base + (size - 1), base.wrapping_add(size)]);
    }
    for &a in &probes {
        assert_eq!(v.region_at(a), old(a), "{what}: {a:#010x}");
        assert_eq!(v.region_fast(a), old(a), "{what}: {a:#010x}, the fast lookup");
    }
    // the accesses at and above 512 MiB: each a fault, as under the old bound, its window recorded
    let high = [OLD_SPAN, OLD_SPAN + 4, 0x8000_0000, 0xFFFF_FFFC];
    let mut views = [v];
    let mut stores = stores;
    let mut ctx = Ctx::new("decode");
    let (mut devs, mut obs) = (Quiet, NoObserver);
    let ac = AccessCtx {
        attrs: AccessAttrs::CPU,
        ..AccessCtx::harness(Time(0))
    };
    let mut bus = Bus {
        views: &mut views,
        view: 0,
        stores: &mut stores,
        devs: &mut devs,
        ctx: &mut ctx,
        obs: &mut obs,
    };
    for a in high {
        assert_eq!(bus.read32(&ac, a), 0, "{what}: {a:#010x}");
    }
    bus.write32(&ac, 0xFFFF_FFFC, 1);
    let v = &views[0];
    let c = v.counters();
    assert_eq!(
        (c.n_reads, c.n_writes, c.n_unmapped, c.n_width_violations),
        (0, 0, 5, 0),
        "{what}: five faults, nothing decoded"
    );
    let windows: Vec<u32> = v.unmapped_sites().0.iter().map(|s| s.window).collect();
    assert_eq!(
        windows,
        [OLD_SPAN, 0x8000_0000, 0xFFFF_0000],
        "{what}: the windows recorded"
    );
}
