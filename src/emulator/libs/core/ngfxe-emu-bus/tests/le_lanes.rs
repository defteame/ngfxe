// SPDX-License-Identifier: MPL-2.0

//! The little-endian lane conformance table, the bus's half: `be32_lanes`' twin for a view of order [`Le`], plus the
//! plain path's answers beside the full path's.
//!
//! The backing holds bytes in guest order and the view assembles them little-endian (byte 0 of a word the least
//! significant), with no address swizzle. Every assertion is on the architectural result; the test word has four
//! distinct bytes, so a big-endian lane map would fail each one.

use ngfxe_emu_bus::{
    Backing, Bus, DecodeGeometry, DevId, DeviceSet, Le, NoObserver, Order, Region, Stores, View, kind,
};
use ngfxe_emu_bus::{ByteOrder, widths};
use ngfxe_emu_core::{Access, AccessCtx, AddrSpace, Ctx, Effects, NetId, Time, ViewId, Width};

const RAM_SIZE: u32 = 0x1_0000;
const MMIO_BASE: u32 = 0x0004_0000;
const MMIO_SIZE: u32 = 0x1_0000;
const PAT: u32 = 0x1122_3344;
const PAT_ADDR: u32 = 0x2000;

/// `(offset, expected, what a big-endian lane map would have returned)`.
const BYTE_LANE: [(u32, u8, u8); 4] = [(0, 0x44, 0x11), (1, 0x33, 0x22), (2, 0x22, 0x33), (3, 0x11, 0x44)];
const HALF_LANE: [(u32, u16, u16); 2] = [(0, 0x3344, 0x1122), (2, 0x1122, 0x3344)];
const STORE_BYTE: [u8; 4] = [0xAA, 0xBB, 0xCC, 0xDD];

/// A halfword-only device, so the lane is observed at the device.
#[derive(Default)]
struct LaneDev {
    reg: [u16; 32],
    last_read: Option<(u32, u8)>,
    last_write: Option<(u32, u8, u32)>,
    n_read: u32,
    n_write: u32,
}

impl DeviceSet for LaneDev {
    fn read(&mut self, _: DevId, a: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        self.last_read = Some((a.off, a.size()));
        self.n_read += 1;
        self.reg.get((a.off >> 1) as usize).map_or(0, |&r| u32::from(r))
    }
    fn write(&mut self, _: DevId, a: &Access, v: u32, _: &mut Stores, _: &mut Effects) {
        self.last_write = Some((a.off, a.size(), v));
        self.n_write += 1;
        if let Some(r) = self.reg.get_mut((a.off >> 1) as usize) {
            *r = v as u16;
        }
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

struct Fix {
    views: [View<Le>; 1],
    stores: Stores,
    ctx: Ctx,
    dev: LaneDev,
    obs: NoObserver,
    ram: Backing,
}

impl Fix {
    fn bus(&mut self) -> Bus<'_, LaneDev, NoObserver, Le> {
        Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.dev,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }
    fn ram(&mut self) -> &mut [u8] {
        self.stores.bytes_mut(self.ram.store)
    }
    /// `word` laid little-endian at `addr`.
    fn seed(&mut self, addr: u32, word: u32) {
        let a = addr as usize;
        self.ram()[a..a + 4].copy_from_slice(&word.to_le_bytes());
    }
}

fn build() -> Fix {
    let mut stores = Stores::new();
    let ram = Backing {
        store: stores.add_zeroed("ram", RAM_SIZE as usize),
        offset: 0,
    };
    let mut view = View::<Le>::with_geometry(ViewId(0), AddrSpace::Data, DecodeGeometry::DEFAULT);
    view.add(
        Region {
            exec_ok: true,
            backing: Some(ram),
            ..Region::new("ram", 0, RAM_SIZE, kind::RAM)
        },
        &stores,
    )
    .unwrap();
    view.add(
        Region {
            widths: widths::W16,
            dev: Some(DevId(0)),
            ..Region::new("lanemmio", MMIO_BASE, MMIO_SIZE, kind::MMIO)
        },
        &stores,
    )
    .unwrap();
    Fix {
        views: [view],
        stores,
        ctx: Ctx::new("le-lanes"),
        dev: LaneDev::default(),
        obs: NoObserver,
        ram,
    }
}

fn cpu() -> AccessCtx {
    AccessCtx {
        attrs: ngfxe_emu_core::AccessAttrs::CPU,
        ..AccessCtx::harness(Time(0))
    }
}

#[test]
fn the_view_says_its_order() {
    let f = build();
    assert_eq!(f.views[0].order(), Order::Le);
    assert_eq!(
        View::new(ViewId(1)).order(),
        Order::Be32,
        "the default view is big-endian"
    );
}

#[test]
fn byte_loads_all_four_lanes() {
    let mut f = build();
    f.seed(PAT_ADDR, PAT);
    let ac = cpu();
    let mut b = f.bus();
    let mut got = [0u8; 4];
    for (i, (off, want, wrong_be)) in BYTE_LANE.iter().enumerate() {
        got[i] = b.read8(&ac, PAT_ADDR + off);
        assert_eq!(got[i], *want, "byte lane {off}");
        assert_ne!(
            got[i], *wrong_be,
            "a big-endian lane map gives a different, plausible byte"
        );
    }
    assert_eq!(b.read32(&ac, PAT_ADDR), PAT);
    assert_eq!(
        u32::from_le_bytes(got),
        PAT,
        "the four bytes reassemble the word, little-endian"
    );
}

#[test]
fn byte_stores_all_four_lanes_touch_one_byte() {
    let mut f = build();
    let dst = 0x2010;
    f.seed(dst, 0);
    let ac = cpu();
    let mut b = f.bus();
    for (i, (off, _, _)) in BYTE_LANE.iter().enumerate() {
        b.write8(&ac, dst + off, STORE_BYTE[i]);
    }
    assert_eq!(b.read32(&ac, dst), 0xDDCC_BBAA);
    let d = dst as usize;
    assert_eq!(
        &f.ram()[d..d + 5],
        &[0xAA, 0xBB, 0xCC, 0xDD, 0x00],
        "a byte store touches ONE byte"
    );
}

#[test]
fn halfword_loads_and_stores_both_lanes() {
    let mut f = build();
    f.seed(PAT_ADDR, PAT);
    let ac = cpu();
    let mut b = f.bus();
    let mut halves = [0u16; 2];
    for (i, (off, want, wrong_be)) in HALF_LANE.iter().enumerate() {
        halves[i] = b.read16(&ac, PAT_ADDR + off);
        assert_eq!(halves[i], *want);
        assert_ne!(halves[i], *wrong_be);
    }
    assert_eq!(u32::from(halves[0]) | (u32::from(halves[1]) << 16), PAT);
    let dst = 0x2020;
    b.write16(&ac, dst, 0x1234);
    b.write16(&ac, dst + 2, 0x5678);
    assert_eq!(b.read32(&ac, dst), 0x5678_1234);
    let d = dst as usize;
    assert_eq!(
        &f.ram()[d..d + 5],
        &[0x34, 0x12, 0x78, 0x56, 0x00],
        "lane 0 is the low half; a halfword store touches TWO bytes"
    );
}

/// Signed loads use the same lanes; the sign extension is the core's.
#[test]
fn signed_loads_use_the_same_lanes() {
    let mut f = build();
    f.seed(0x2050, 0x0102_FF80);
    let ac = cpu();
    let mut b = f.bus();
    assert_eq!(i32::from(b.read8(&ac, 0x2050) as i8) as u32, 0xFFFF_FF80);
    assert_eq!(i32::from(b.read8(&ac, 0x2051) as i8) as u32, 0xFFFF_FFFF);
    assert_eq!(i32::from(b.read16(&ac, 0x2050) as i16) as u32, 0xFFFF_FF80);
    assert_eq!(i32::from(b.read16(&ac, 0x2052) as i16) as u32, 0x0000_0102);
}

/// A byte lock at a word's least significant byte is the byte at `word+0` here (`word+3` under BE-32).
#[test]
fn the_least_significant_byte_is_at_the_word_s_address() {
    let mut f = build();
    let word = 0x2030;
    f.seed(word, 0x5A5A_5A00);
    let ac = cpu();
    let mut b = f.bus();
    let old = b.read8(&ac, word);
    b.write8(&ac, word, 1);
    assert_eq!(old, 0, "the byte at word+0 is the free lock");
    let a = word as usize;
    assert_eq!(
        &f.ram()[a..a + 4],
        &[0x01, 0x5A, 0x5A, 0x5A],
        "and it touched nothing else"
    );
    // the word form lays down the stored word least-significant byte first
    let mut b = f.bus();
    b.write32(&ac, 0x2040, 0x0102_0304);
    assert_eq!(&f.ram()[0x2040..0x2044], &[4, 3, 2, 1]);
}

/// The bus truncates an unaligned address to its width, in either order.
#[test]
fn unaligned_accesses_truncate_on_the_bus() {
    let mut f = build();
    f.seed(PAT_ADDR, PAT);
    let ac = cpu();
    let mut b = f.bus();
    for k in 1..=3u32 {
        assert_eq!(
            b.read32(&ac, PAT_ADDR + k),
            PAT,
            "the bus reads the aligned word at +{k}"
        );
    }
    assert_eq!(b.read16(&ac, PAT_ADDR + 1), 0x3344);
    b.write32(&ac, PAT_ADDR + 2, 0xCAFE_F00D);
    assert_eq!(
        b.read32(&ac, PAT_ADDR),
        0xCAFE_F00D,
        "an unaligned store lands at the aligned word"
    );
}

/// A device sees values, not lanes: it is handed the architectural offset and value in either order.
#[test]
fn mmio_halfword_offsets_reach_the_device_unswizzled() {
    let mut f = build();
    f.dev.reg[0x0E >> 1] = 0xC00E;
    f.dev.reg[0x08 >> 1] = 0x1008;
    let ac = cpu();
    let mut b = f.bus();
    let v = b.read16(&ac, MMIO_BASE + 0x0E);
    assert_eq!(v, 0xC00E);
    b.write16(&ac, MMIO_BASE + 0x0E, v);
    assert_eq!(b.read16(&ac, MMIO_BASE + 0x08), 0x1008);
    assert_eq!(f.dev.last_write, Some((0x0E, 2, 0xC00E)));
    assert_eq!(f.dev.last_read, Some((0x08, 2)));
    assert_eq!((f.dev.n_read, f.dev.n_write), (2, 1), "no stray transactions");
    let _ = f.bus().read8(&ac, MMIO_BASE + 0x0F);
    assert_eq!(
        f.views[0].counters().n_width_violations,
        1,
        "a byte access to the halfword-only window is refused"
    );
}

/// The plain path answers as the full path does in this order: loads of each width, and stores.
#[test]
fn the_plain_path_is_the_full_path_s_answer() {
    let mut f = build();
    f.seed(PAT_ADDR, PAT);
    let ac = cpu();
    for (w, at) in [(Width::W8, 1), (Width::W16, 2), (Width::W32, 0)] {
        let plain = f.views[0].read_plain(&f.stores, PAT_ADDR + at, w);
        let full = match w {
            Width::W8 => u32::from(f.bus().read8(&ac, PAT_ADDR + at)),
            Width::W16 => u32::from(f.bus().read16(&ac, PAT_ADDR + at)),
            Width::W32 => f.bus().read32(&ac, PAT_ADDR + at),
        };
        assert_eq!(plain, Some(full), "{w:?}");
    }
    assert_eq!(f.views[0].read_plain(&f.stores, PAT_ADDR, Width::W16), Some(0x3344));
    assert!(f.views[0].write_plain(&mut f.stores, 0x2060, Width::W32, 0xA1B2_C3D4));
    assert!(f.views[0].write_plain(&mut f.stores, 0x2064, Width::W16, 0xE5F6));
    assert_eq!(&f.ram()[0x2060..0x2066], &[0xD4, 0xC3, 0xB2, 0xA1, 0xF6, 0xE5]);
    assert_eq!(f.bus().read32(&ac, 0x2060), 0xA1B2_C3D4);
    assert_eq!(
        f.views[0].read_plain(&f.stores, MMIO_BASE, Width::W16),
        None,
        "a device's: the full path's"
    );
    assert_eq!(Le::load(&[1, 2]), 0x0201);
}
