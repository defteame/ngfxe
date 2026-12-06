// SPDX-License-Identifier: MPL-2.0

//! The region-based address space: the RH-20 map's layout (external RAM through 0x03100003, the DSP boot window, the
//! dead regions), overlap refused, big-endian lanes, the flash bypass alias reading through, width policing, faults
//! under the ABORT and ZERO policies, the part's bus-fault answer asked only for the processor's own accesses, peek
//! that is not a read, and the sentinel.
//!
//! The alias vectors are synthesised (a branch encoded from its target, made-up handler addresses): no firmware byte
//! is in this file.

use ngfxe_emu_bus::{
    AddError, Backing, Bus, BusFault, BusFaultKind, DevId, DeviceSet, NoObserver, Region, SENTINEL, Stores, View, kind,
    widths,
};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, Ctx, Effects, FaultPolicy, NetId, Origin, RegionKind, ResultCode, Time, ViewId,
};

const PDRAM_BASE: u32 = 0x0000_0000;
const PDRAM_SIZE: u32 = 0x0010_0000;
const DSPWIN_BASE: u32 = 0x007F_FF00;
const DSPWIN_SIZE: u32 = 0x100;
const BOOTROM_BASE: u32 = 0x0084_0000;
const BOOTROM_SIZE: u32 = 0x2000;
const FLASH_BASE: u32 = 0x0100_0000;
const FLASH_SIZE: u32 = 0x0100_0000;
const SRAM_BASE: u32 = 0x0300_0000;
const SRAM_DECODE: u32 = 0x0010_0004; // NOT 0x00100000: 04.08 zeroes 4 bytes at 0x03100000
const SHARED_BASE: u32 = 0x0500_0000;
const SHARED_SIZE: u32 = 0x1_0000;
const MMIO_BASE: u32 = 0x0600_0000;
const MMIO_SIZE: u32 = 0x2_0000;
const DMA_BASE: u32 = 0x0610_0000;
const DMA_SIZE: u32 = 0x1000;
const ALIAS_BASE: u32 = 0x0900_0000;

/// The bus-fault answer's log, and whether the answer is wired.
#[derive(Default)]
struct Part {
    hook: bool,
    n: u32,
    kind: Option<BusFaultKind>,
    addr: u32,
    size: u8,
    is_write: bool,
}

impl DeviceSet for Part {
    fn read(&mut self, _: DevId, _: &Access, _: &mut Stores, _: &mut Effects) -> u32 {
        0
    }
    fn write(&mut self, _: DevId, _: &Access, _: u32, _: &mut Stores, _: &mut Effects) {}
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
    fn bus_fault(&mut self, k: BusFaultKind, _: &AccessCtx, addr: u32, size: u8, w: bool) -> Option<BusFault> {
        if !self.hook {
            return None;
        }
        self.n += 1;
        self.kind = Some(k);
        self.addr = addr;
        self.size = size;
        self.is_write = w;
        matches!(k, BusFaultKind::Undecoded | BusFaultKind::Fetch).then_some(BusFault {
            abort: true,
            source: "the hook's words",
        })
    }
}

struct Fix {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    part: Part,
    obs: NoObserver,
    ac: AccessCtx,
    pdram: Option<Backing>,
    flash: Option<Backing>,
    bootrom: Option<Backing>,
}

impl Fix {
    fn bus(&mut self) -> Bus<'_, Part, NoObserver> {
        Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.part,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        name: &'static str,
        base: u32,
        size: u32,
        k: RegionKind,
        backed: bool,
        wr: bool,
        exec: bool,
        w: u8,
        alias: i32,
    ) -> Option<Backing> {
        let backing = backed.then(|| Backing {
            store: self.stores.add_zeroed(name, size as usize),
            offset: 0,
        });
        let r = Region {
            widths: w,
            exec_ok: exec,
            writable: wr,
            backing,
            alias_delta: alias,
            ..Region::new(name, base, size, k)
        };
        self.views[0].add(r, &self.stores).unwrap();
        backing
    }

    fn mem(&mut self, b: Option<Backing>) -> &mut [u8] {
        self.stores.bytes_mut(b.unwrap().store)
    }
}

fn build() -> Fix {
    let mut f = Fix {
        views: [View::new(ViewId(0))],
        stores: Stores::new(),
        ctx: Ctx::new("space"),
        part: Part::default(),
        obs: NoObserver,
        ac: AccessCtx {
            origin: Origin {
                pc: 0x0109_0000,
                lr: 0x0109_0004,
                mode: 0,
            },
            ..AccessCtx::harness(Time(0))
        },
        pdram: None,
        flash: None,
        bootrom: None,
    };
    f.pdram = f.add(
        "pdram",
        PDRAM_BASE,
        PDRAM_SIZE,
        kind::RAM,
        true,
        true,
        true,
        widths::ALL,
        0,
    );
    f.add(
        "dspwin",
        DSPWIN_BASE,
        DSPWIN_SIZE,
        kind::RAM,
        true,
        true,
        false,
        widths::ALL,
        0,
    );
    f.bootrom = f.add(
        "bootrom",
        BOOTROM_BASE,
        BOOTROM_SIZE,
        kind::ROM,
        true,
        false,
        true,
        widths::ALL,
        0,
    );
    f.flash = f.add(
        "flash",
        FLASH_BASE,
        FLASH_SIZE,
        kind::FLASH,
        true,
        false,
        true,
        widths::ALL,
        0,
    );
    // exec_ok FALSE: external RAM's decode size (0x00100004) is neither a power of two nor aligned
    f.add(
        "sram",
        SRAM_BASE,
        SRAM_DECODE,
        kind::RAM,
        true,
        true,
        false,
        widths::ALL,
        0,
    );
    f.add(
        "shared",
        SHARED_BASE,
        SHARED_SIZE,
        kind::RAM,
        true,
        true,
        false,
        widths::ALL,
        0,
    );
    // the alias reads THROUGH to flash: no backing of its own
    f.add(
        "flash-alias",
        ALIAS_BASE,
        FLASH_SIZE,
        kind::FLASH,
        false,
        false,
        true,
        widths::ALL,
        -((ALIAS_BASE - FLASH_BASE) as i32),
    );
    f
}

#[test]
fn layout() {
    let f = build();
    let v = &f.views[0];
    assert!(v.region_at(PDRAM_BASE).is_some());
    assert!(v.region_at(PDRAM_BASE + PDRAM_SIZE - 1).is_some());
    assert!(v.region_at(PDRAM_BASE + PDRAM_SIZE).is_none());
    // THE ONE THAT ABORTS IF WRONG: 04.07/04.08/05.15 declare a 4-byte ZI region at 0x03100000
    assert!(v.region_at(0x0310_0000).is_some(), "external RAM must reach 0x03100000");
    assert!(
        v.region_at(0x0310_0003).is_some(),
        "external RAM must reach through 0x03100003"
    );
    assert!(v.region_at(0x0310_0004).is_none());
    // the DSP boot window: both ends of the 254-byte copy decode
    assert!(v.region_at(0x007F_FF00).is_some());
    assert!(v.region_at(0x007F_FF00 + 253).is_some());
    // dead regions, declared by the scatter tables and referenced by nothing
    for dead in [0x0200_0000u32, 0x0260_0000, 0x0280_0000, 0x0400_0000, 0x0510_0000] {
        assert!(v.region_at(dead).is_none(), "{dead:#010x} is dead");
    }
    assert_eq!(v.region_named("sram"), Some(4));
    assert_eq!(v.regions().len(), 7);
}

#[test]
fn overlap_refused() {
    let mut f = build();
    let dup = Region::new("shadow", FLASH_BASE + 0x1000, 0x1000, kind::RAM);
    assert_eq!(f.views[0].add(dup, &f.stores), Err(AddError::Overlap { with: 3 }));
    assert_eq!(AddError::Overlap { with: 3 }.code(), ResultCode::ErrInval);
    let zero = Region::new("zero", 0x0A00_0000, 0, kind::RAM);
    assert_eq!(f.views[0].add(zero, &f.stores), Err(AddError::ZeroSize));
    let high = Region::new("high", 0x0FFF_F000, 0x2000, kind::RAM);
    assert_eq!(f.views[0].add(high, &f.stores), Err(AddError::OutOfRange));
    // an executable backed region must be power-of-two sized and size-aligned (mGBA's activeMask)
    let s = f.stores.add_zeroed("odd", 0x3000);
    let mut odd = Region::new("odd", 0x0A00_0000, 0x3000, kind::RAM);
    odd.exec_ok = true;
    odd.backing = Some(Backing { store: s, offset: 0 });
    assert_eq!(f.views[0].add(odd, &f.stores), Err(AddError::ExecGeometry));
    // wiring that would be dereferenced unchecked: a backing outside its store, an MMIO region with no device
    let mut big = Region::new("big", 0x0A00_0000, 0x4000, kind::RAM);
    big.backing = Some(Backing { store: s, offset: 0 });
    assert_eq!(f.views[0].add(big, &f.stores), Err(AddError::Wiring));
    assert_eq!(
        f.views[0].add(Region::new("mmio", 0x0A00_0000, 0x100, kind::MMIO), &f.stores),
        Err(AddError::Wiring)
    );
    // a view holds its geometry's capacity of regions (the default's 64)
    let mut v = View::new(ViewId(0));
    for i in 0..v.geometry().regions() as u32 {
        v.add(Region::new("r", 0x0B00_0000 + i * 0x100, 0x100, kind::RAM), &f.stores)
            .unwrap();
    }
    assert_eq!(
        v.add(Region::new("r", 0x0C00_0000, 0x100, kind::RAM), &f.stores),
        Err(AddError::Full)
    );
    assert_eq!(AddError::Full.code(), ResultCode::ErrNomem);
}

#[test]
fn big_endian() {
    let mut f = build();
    let ac = f.ac;
    f.bus().write32(&ac, 0x1000, 0x1122_3344);
    assert_eq!(
        &f.mem(f.pdram)[0x1000..0x1004],
        &[0x11, 0x22, 0x33, 0x44],
        "the MSB at the LOWEST address"
    );
    let mut b = f.bus();
    assert_eq!(b.read32(&ac, 0x1000), 0x1122_3344);
    assert_eq!(b.read16(&ac, 0x1000), 0x1122);
    assert_eq!(b.read16(&ac, 0x1002), 0x3344);
    assert_eq!(
        [
            b.read8(&ac, 0x1000),
            b.read8(&ac, 0x1001),
            b.read8(&ac, 0x1002),
            b.read8(&ac, 0x1003)
        ],
        [0x11, 0x22, 0x33, 0x44]
    );
    // halfword and byte writes land in the right lane
    b.write16(&ac, 0x1000, 0xAABB);
    b.write8(&ac, 0x1003, 0xEE);
    assert_eq!(b.read32(&ac, 0x1000), 0xAABB_33EE);
    assert_eq!(&f.mem(f.pdram)[0x1000..0x1002], &[0xAA, 0xBB]);
}

/// `B target` at `pc` in big-endian ARM: `0xEA` and the signed word offset from `pc + 8`.
fn arm_branch(pc: u32, target: u32) -> u32 {
    0xEA00_0000 | ((target.wrapping_sub(pc + 8) >> 2) & 0x00FF_FFFF)
}

#[test]
fn alias() {
    let mut f = build();
    let ac = f.ac;
    let word = arm_branch(0x0100_0100, 0x0109_0000);
    f.mem(f.flash)[0x100..0x104].copy_from_slice(&word.to_be_bytes());
    let mut b = f.bus();
    let direct = b.read32(&ac, 0x0100_0100);
    let via = b.read32(&ac, 0x0900_0100);
    assert_eq!(direct, word);
    assert_eq!(via, direct, "the alias must read THROUGH, not from a copy");
    // and the word decodes to its target: the entry rule
    let imm = direct & 0x00FF_FFFF;
    let off = if imm & 0x0080_0000 != 0 { imm | 0xFF00_0000 } else { imm };
    assert_eq!(0x0100_0108u32.wrapping_add(off << 2), 0x0109_0000);

    // eight big-endian words in a row, read through both windows
    let table: [u32; 8] = [
        0,
        0x0123_4560,
        0x0123_4540,
        0x0000_2400,
        0x0000_2400,
        0,
        0x0123_4580,
        0x0000_2500,
    ];
    let tbl = 0x016B_ABFCu32;
    for (i, w) in table.iter().enumerate() {
        let o = (tbl - FLASH_BASE) as usize + i * 4;
        f.mem(f.flash)[o..o + 4].copy_from_slice(&w.to_be_bytes());
    }
    let mut b = f.bus();
    for (i, w) in table.iter().enumerate() {
        let a = tbl + i as u32 * 4;
        assert_eq!(b.read32(&ac, a), *w);
        assert_eq!(
            b.read32(&ac, a - FLASH_BASE + ALIAS_BASE),
            *w,
            "the alias must agree word for word"
        );
    }
}

#[test]
fn width_policing() {
    let mut f = build();
    let ac = f.ac;
    f.add(
        "mmio-hw",
        MMIO_BASE,
        MMIO_SIZE,
        kind::RAM,
        true,
        true,
        false,
        widths::W16,
        0,
    );
    f.add(
        "dma",
        DMA_BASE,
        DMA_SIZE,
        kind::RAM,
        true,
        true,
        false,
        widths::W16 | widths::W32,
        0,
    );
    let v0 = f.views[0].counters().n_width_violations;
    f.bus().write16(&ac, MMIO_BASE, 0x2800);
    assert_eq!(f.views[0].counters().n_width_violations, v0, "legal");
    f.bus().write32(&ac, MMIO_BASE, 0x1234_5678);
    assert_eq!(f.views[0].counters().n_width_violations, v0 + 1, "32-bit is not");
    assert!(
        f.ctx.fx.pending_abort().is_some(),
        "a width violation must be loud, not silently split"
    );
    // the DMA block accepts 32-bit, decomposed big-endian: [addr+0] is bits 31:16
    let _ = f.ctx.fx.take_abort();
    let v0 = f.views[0].counters().n_width_violations;
    let mut b = f.bus();
    b.write32(&ac, DMA_BASE, 0x0000_280C);
    assert_eq!(b.read16(&ac, DMA_BASE), 0x0000);
    assert_eq!(b.read16(&ac, DMA_BASE + 2), 0x280C);
    assert_eq!(f.views[0].counters().n_width_violations, v0);
}

#[test]
fn faults() {
    let mut f = build();
    let ac = f.ac;
    // unmapped: an abort, flagged UNMODELLED
    assert_eq!(f.ctx.fx.fault_policy(), FaultPolicy::Abort);
    let _ = f.bus().read32(&ac, 0x0200_0000);
    let ab = *f.ctx.fx.pending_abort().unwrap();
    assert!(ab.unmodelled && !ab.bus);
    assert_eq!((ab.addr, ab.pc, ab.region), (0x0200_0000, 0x0109_0000, "unmapped"));
    // a write to ROM is a FAULT, not a silent no-op
    let _ = f.ctx.fx.take_abort();
    f.mem(f.bootrom)[0] = 0x5A;
    f.bus().write8(&ac, BOOTROM_BASE, 0xFF);
    let ab = *f.ctx.fx.pending_abort().expect("a write to ROM must fault");
    assert_eq!(f.mem(f.bootrom)[0], 0x5A, "and must not land");
    assert!(!ab.unmodelled, "ROM is modelled; the guest is the one at fault");
    assert_eq!(ab.region, "bootrom");
    // ZERO policy answers instead of aborting, and still counts
    f.ctx = Ctx::new("space-zero");
    f.ctx.fx.set_fault_policy(FaultPolicy::Zero);
    let n0 = f.views[0].counters().n_unmapped;
    assert_eq!(f.bus().read32(&ac, 0x0200_0000), 0);
    assert!(f.ctx.fx.pending_abort().is_none());
    assert_eq!(f.views[0].counters().n_unmapped, n0 + 1);
    // ONES answers width-correctly
    f.ctx.fx.set_fault_policy(FaultPolicy::Ones);
    let mut b = f.bus();
    assert_eq!(
        (
            b.read8(&ac, 0x0200_0000),
            b.read16(&ac, 0x0200_0000),
            b.read32(&ac, 0x0200_0000)
        ),
        (0xFF, 0xFFFF, 0xFFFF_FFFF)
    );
    // the unmapped report: every fault records its window, the ROM write's too
    let report = alloc_report(&f.views[0]);
    assert_eq!(
        report,
        "unmapped  6 access(es) over 2 window(s)  -- NO TRACE RECORD IS WRITTEN FOR THESE\n          \
         0x02000000       5 rd       0 wr   first 0x02000000 at pc 0x01090000\n          \
         0x00840000       0 rd       1 wr   first 0x00840000 at pc 0x01090000\n"
    );
}

fn alloc_report(v: &View) -> String {
    format!("{}", v.unmapped_report())
}

#[test]
fn unmapped_windows_are_remembered_not_just_counted() {
    let mut f = build();
    f.ctx.fx.set_fault_policy(FaultPolicy::Zero);
    assert_eq!(alloc_report(&f.views[0]), "unmapped  none\n");
    let ac = f.ac;
    for w in 0..18u32 {
        let _ = f.bus().read8(&ac, 0x0A00_0000 + (w << 16));
    }
    let (sites, dropped) = f.views[0].unmapped_sites();
    assert_eq!((sites.len(), dropped), (16, 2), "counted, never silently dropped");
    assert!(
        alloc_report(&f.views[0]).ends_with("(+2 further distinct window(s) NOT recorded -- the table holds 16)\n")
    );
}

#[test]
fn bus_fault_hook() {
    let mut f = build();
    f.part.hook = true;
    f.ctx.fx.set_fault_policy(FaultPolicy::Zero); // the runner's
    let harness = f.ac;
    // the harness's access, or a DMA's: not the CPU's, so not asked
    let _ = f.bus().read32(&harness, 0x0200_0000);
    assert_eq!(f.part.n, 0);
    assert!(f.ctx.fx.pending_abort().is_none());
    // the CPU's: asked, and a bus abort under ZERO too; the policy's value is still what the access returns
    let cpu = AccessCtx {
        attrs: AccessAttrs::CPU,
        ..harness
    };
    let n0 = f.views[0].counters().n_unmapped;
    assert_eq!(f.bus().read16(&cpu, 0x0200_0002), 0);
    assert_eq!(
        (f.part.n, f.part.kind, f.part.addr, f.part.size, f.part.is_write),
        (1, Some(BusFaultKind::Undecoded), 0x0200_0002, 2, false)
    );
    let ab = *f.ctx.fx.pending_abort().unwrap();
    assert!(ab.bus);
    assert_eq!((ab.addr, ab.region), (0x0200_0002, "the hook's words"));
    assert_eq!(f.views[0].counters().n_unmapped, n0 + 1);
    // a write to ROM is asked about as READ_ONLY; with no answer the policy decides
    let _ = f.ctx.fx.take_abort();
    f.bus().write8(&cpu, BOOTROM_BASE, 0xFF);
    assert_eq!((f.part.kind, f.part.is_write), (Some(BusFaultKind::ReadOnly), true));
    assert!(f.ctx.fx.pending_abort().is_none());
    f.ctx.fx.set_fault_policy(FaultPolicy::Abort);
    f.bus().write8(&cpu, BOOTROM_BASE, 0xFF);
    let ab = *f.ctx.fx.pending_abort().unwrap();
    assert!(!ab.bus);
    assert_eq!(ab.region, "bootrom");
    // a width the region refuses is asked about as WIDTH
    f.add(
        "mmio-hw",
        MMIO_BASE,
        MMIO_SIZE,
        kind::RAM,
        true,
        true,
        false,
        widths::W16,
        0,
    );
    let _ = f.ctx.fx.take_abort();
    f.ctx.fx.set_fault_policy(FaultPolicy::Zero);
    f.bus().write32(&cpu, MMIO_BASE, 0x1234_5678);
    assert_eq!((f.part.kind, f.part.size), (Some(BusFaultKind::Width), 4));
    assert!(f.ctx.fx.pending_abort().is_none());
    // the CPU binding's question about a fetch: the hook's words, or the space's own
    let bf = f.bus().fetch_fault(&cpu, 0x0200_0000, 4);
    assert!(bf.abort);
    assert_eq!(
        (f.part.kind, bf.source),
        (Some(BusFaultKind::Fetch), "the hook's words")
    );
    f.part.hook = false;
    let bf = f.bus().fetch_fault(&cpu, 0x0200_0000, 4);
    assert!(bf.abort);
    assert_eq!(bf.source, "no executable region decodes it");
}

#[test]
fn peek_is_not_read() {
    let mut f = build();
    f.mem(f.pdram)[0x20] = 0xDE;
    f.mem(f.pdram)[0x21] = 0xAD;
    f.mem(f.flash)[0] = 0x11;
    let r0 = f.views[0].counters().n_reads;
    let b = f.bus();
    let mut buf = [0u8; 2];
    assert!(b.peek(0x20, &mut buf));
    assert_eq!(buf, [0xDE, 0xAD]);
    // peeking an unmapped address fails cleanly rather than aborting
    assert!(!b.peek(0x0200_0000, &mut buf));
    // peek reads THROUGH the alias too
    let mut one = [0u8];
    assert!(b.peek(0x0900_0000, &mut one));
    assert_eq!(one, [0x11]);
    assert_eq!(f.views[0].counters().n_reads, r0, "peek must not count as a read");
    assert!(f.ctx.fx.pending_abort().is_none(), "peek must never fault");
}

#[test]
fn sentinel() {
    assert_eq!(&SENTINEL[..4], &[0xEA, 0xFF, 0xFF, 0xFE], "`B .` in big-endian ARM");
    for (i, b) in SENTINEL.iter().enumerate() {
        assert_eq!(*b, SENTINEL[i & 3]);
    }
    let f = build();
    assert_eq!(
        f.views[0].fetch_region(0x0100_0000),
        Some(3),
        "flash: executable and backed"
    );
    assert_eq!(
        f.views[0].fetch_region(0x0300_0000),
        None,
        "external RAM is not executable"
    );
    assert_eq!(
        f.views[0].fetch_region(0x0900_0000),
        None,
        "the alias has no backing of its own"
    );
}
