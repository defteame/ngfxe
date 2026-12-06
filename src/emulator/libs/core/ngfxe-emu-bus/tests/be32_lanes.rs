// SPDX-License-Identifier: MPL-2.0

//! The BE-32 lane conformance table, the bus's half: which byte a byte load at `A+n` returns, which half a halfword
//! load returns, where a byte store lands, and what offset and width a halfword-only device is handed. The instruction
//! half (sign extension, the unaligned-load rotate, SWP sequencing) is the ARM core's, which runs these same
//! expectations through its loads and stores (`ngfxe-cpu-arm`'s `tests/be32_lanes.rs`).
//!
//! The guest is ARMv4T big-endian BE-32 word-invariant and the backing holds bytes in guest order (byte 0 of a word the
//! most significant), so there is no `addr ^ 3` anywhere. Every assertion is on the architectural result. The test word
//! has four distinct bytes: a palindrome would pass under a wrong lane map.

use ngfxe_emu_bus::{Backing, Bus, DevId, DeviceSet, NoObserver, Region, Stores, View, kind, widths};
use ngfxe_emu_core::{Access, AccessCtx, Ctx, Effects, NetId, Time, ViewId};

const RAM_SIZE: u32 = 0x1_0000;
const MMIO_BASE: u32 = 0x0004_0000;
const MMIO_SIZE: u32 = 0x1_0000;
const PAT: u32 = 0x1122_3344;
const PAT_ADDR: u32 = 0x2000;

/// `(offset, expected, what a little-endian lane map would have returned)`.
const BYTE_LANE: [(u32, u8, u8); 4] = [(0, 0x11, 0x44), (1, 0x22, 0x33), (2, 0x33, 0x22), (3, 0x44, 0x11)];
const HALF_LANE: [(u32, u16, u16); 2] = [(0, 0x1122, 0x3344), (2, 0x3344, 0x1122)];
const STORE_BYTE: [u8; 4] = [0xAA, 0xBB, 0xCC, 0xDD];

/// A halfword-only device, so the lane is observed at the device, where an `addr ^ 2` would do real damage.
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
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    dev: LaneDev,
    obs: NoObserver,
    ram: Backing,
}

impl Fix {
    fn bus(&mut self) -> Bus<'_, LaneDev, NoObserver> {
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
    fn seed(&mut self, addr: u32, word: u32) {
        let a = addr as usize;
        self.ram()[a..a + 4].copy_from_slice(&word.to_be_bytes());
    }
}

fn build() -> Fix {
    let mut stores = Stores::new();
    let ram = Backing {
        store: stores.add_zeroed("ram", RAM_SIZE as usize),
        offset: 0,
    };
    let mut view = View::new(ViewId(0));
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
        ctx: Ctx::new("be32-lanes"),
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
fn byte_loads_all_four_lanes() {
    let mut f = build();
    f.seed(PAT_ADDR, PAT);
    let ac = cpu();
    let mut b = f.bus();
    let mut got = [0u8; 4];
    for (i, (off, want, wrong_le)) in BYTE_LANE.iter().enumerate() {
        got[i] = b.read8(&ac, PAT_ADDR + off);
        assert_eq!(got[i], *want, "byte lane {off}");
        assert_ne!(
            got[i], *wrong_le,
            "a little-endian lane map gives a different, plausible byte"
        );
    }
    assert_eq!(b.read32(&ac, PAT_ADDR), PAT);
    assert_eq!(
        u32::from_be_bytes(got),
        PAT,
        "the four bytes reassemble the word, big-endian"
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
    assert_eq!(b.read32(&ac, dst), 0xAABB_CCDD);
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
    for (i, (off, want, wrong_le)) in HALF_LANE.iter().enumerate() {
        halves[i] = b.read16(&ac, PAT_ADDR + off);
        assert_eq!(halves[i], *want);
        assert_ne!(halves[i], *wrong_le);
    }
    assert_eq!((u32::from(halves[0]) << 16) | u32::from(halves[1]), PAT);
    let dst = 0x2020;
    b.write16(&ac, dst, 0x1234);
    b.write16(&ac, dst + 2, 0x5678);
    assert_eq!(b.read32(&ac, dst), 0x1234_5678);
    let d = dst as usize;
    assert_eq!(
        &f.ram()[d..d + 5],
        &[0x12, 0x34, 0x56, 0x78, 0x00],
        "lane 0 is the high half; a halfword store touches TWO bytes"
    );
}

/// Signed loads use the same lanes; the sign extension is the core's (`LDRSB`/`LDRSH`).
#[test]
fn signed_loads_use_the_same_lanes() {
    let mut f = build();
    f.seed(0x2050, 0x0102_FF80);
    let ac = cpu();
    let mut b = f.bus();
    assert_eq!(i32::from(b.read8(&ac, 0x2053) as i8) as u32, 0xFFFF_FF80);
    assert_eq!(i32::from(b.read8(&ac, 0x2052) as i8) as u32, 0xFFFF_FFFF);
    assert_eq!(i32::from(b.read16(&ac, 0x2052) as i16) as u32, 0xFFFF_FF80);
    assert_eq!(i32::from(b.read16(&ac, 0x2050) as i16) as u32, 0x0000_0102);
}

/// Zero extension needs a byte with bit 7 SET: PAT's bytes are all below 0x80, so it cannot tell `LDRB` from `LDRSB`.
#[test]
fn zero_extension_high_bit() {
    let mut f = build();
    f.seed(0x2080, 0x8899_AABB);
    let ac = cpu();
    let mut b = f.bus();
    assert_eq!(u32::from(b.read8(&ac, 0x2080)), 0x88);
    assert_eq!(u32::from(b.read8(&ac, 0x2083)), 0xBB);
    assert_eq!(u32::from(b.read16(&ac, 0x2080)), 0x8899);
    assert_eq!(u32::from(b.read16(&ac, 0x2082)), 0xAABB);
}

/// The firmware's byte spin-lock reads and writes the byte at `word+3`, the least significant under BE-32; a
/// little-endian lane would read `word+0`, see the lock held and spin forever. (`SWPB` is the core's; on the bus it is
/// one read and one write.)
#[test]
fn swap_byte_lane_is_the_lsb() {
    let mut f = build();
    let word = 0x2030;
    f.seed(word, 0x5A5A_5A00);
    let ac = cpu();
    let mut b = f.bus();
    let old = b.read8(&ac, word + 3);
    b.write8(&ac, word + 3, 1);
    assert_eq!(old, 0, "the byte at word+3 is the free lock");
    let (r, w) = (f.views[0].counters().n_reads, f.views[0].counters().n_writes);
    assert_eq!((r, w), (1, 1), "one read and one write on the bus");
    let a = word as usize;
    assert_eq!(
        &f.ram()[a..a + 4],
        &[0x5A, 0x5A, 0x5A, 0x01],
        "and it touched nothing else"
    );
    // the word form lays down the stored word most-significant byte first
    f.seed(0x2040, 0xDEAD_BEEF);
    let mut b = f.bus();
    assert_eq!(b.read32(&ac, 0x2040), 0xDEAD_BEEF);
    b.write32(&ac, 0x2040, 0x0102_0304);
    assert_eq!(&f.ram()[0x2040..0x2044], &[1, 2, 3, 4]);
}

/// The bus truncates an unaligned address to its width (`addr & ~3`, `addr & ~1`): an unaligned `LDR`'s ARMv4 rotate
/// is the core's (`ngfxe-cpu-arm`'s, though mGBA leaves it to its bus), and `LDRH` at an odd address reads the aligned
/// half.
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
        assert_ne!(
            PAT.rotate_right(8 * k),
            PAT,
            "the core's rotate would be observable, so this is not vacuous"
        );
    }
    assert_eq!(b.read16(&ac, PAT_ADDR + 1), 0x1122);
    b.write32(&ac, PAT_ADDR + 2, 0xCAFE_F00D);
    assert_eq!(
        b.read32(&ac, PAT_ADDR),
        0xCAFE_F00D,
        "an unaligned store lands at the aligned word"
    );
}

/// The device is handed the architectural offset: a halfword register at `word+2` stays at `+2` (the cases
/// `ldrh/strh r0,[r1,#0xE]` and `ldrh r0,[r1,#8]`, on a synthetic halfword-only device).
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
    let v8 = b.read16(&ac, MMIO_BASE + 0x08);
    assert_eq!(v8, 0x1008);
    assert_eq!(
        f.dev.last_write,
        Some((0x0E, 2, 0xC00E)),
        "the device must see offset 0x0E, not 0x0C (addr^2)"
    );
    assert_eq!(f.dev.last_read, Some((0x08, 2)));
    assert_eq!((f.dev.n_read, f.dev.n_write), (2, 1), "no stray transactions");
    assert_eq!(
        f.views[0].counters().n_width_violations,
        0,
        "the halfword-only window was not split or widened"
    );
    // an MMIO read hands the device the unaligned offset and truncates the answer to the width
    let _ = f.bus().read8(&ac, MMIO_BASE + 0x0F);
    assert_eq!(
        f.views[0].counters().n_width_violations,
        1,
        "a byte access to the halfword-only window is refused"
    );
}
