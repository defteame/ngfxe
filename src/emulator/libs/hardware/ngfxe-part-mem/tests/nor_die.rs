// SPDX-License-Identifier: MPL-2.0

//! The die alone: no CPU, no firmware, no board data; a machine context and one 16 MiB store for its array. Every
//! command goes through the device bracket (enter the callback, the access, leave, drain), so the deferred-action rule
//! is tested, not assumed. Accesses carry master time at the UPP boards' 90 master ticks a tick, so the die's tick
//! arithmetic runs through the conversion.

#[path = "support/parts.rs"]
mod parts;
#[path = "support/tiku.rs"]
mod tiku;

use ngfxe_device_bench::{NullSink, round_trip_bytes};
use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{Access, AccessCtx, AccessKind, AddrSpace, Ctx, FaultPolicy, Origin, StoreId, Time, Width};
use ngfxe_part_mem::nor::cmd::*;
use ngfxe_part_mem::nor::die::{fault, mode, op};
use ngfxe_part_mem::nor::{CellOrder, Cmdset, Nor, NorConfig, NorDieSection, NorJedec, NorTiming, sector_of};
use parts::{MASTER_PER_TICK, TIMING_1V8_BURST_128M, geom_128m_top_boot};

const DIE_BYTES: usize = 0x100_0000;
/// Where RH-20 talks to the flash: 04.08's read-ID passes command base 0x01A00000, die offset 0x00A00000, PMM category
/// 2, a partition other than the one the code runs from (RAM 0x0730) \[C\].
const CMD_OFF: u32 = 0x00A0_0000;
/// PMM page 102, the last 64 KiB sector \[C\].
const MAIN_SECTOR: u32 = 0x00FE_0000;
/// PMM page 2, the first 8 KiB parameter sector \[C\].
const PARAM_SECTOR: u32 = 0x00FF_0000;

/// The fixture: a context, the access context, the die over its store.
struct Fx {
    ctx: Ctx,
    stores: Stores,
    store: StoreId,
    nor: Nor,
}

impl Fx {
    fn new(name: &'static str, set: Cmdset, mfr: u16, dev: u16, ext: u16) -> Fx {
        Fx::with_order(name, set, NorJedec { mfr, dev, ext }, CellOrder::Be)
    }

    /// A die whose cells are laid in `order`.
    fn with_order(name: &'static str, set: Cmdset, jedec: NorJedec, order: CellOrder) -> Fx {
        Fx::with_words(name, set, jedec, None, order)
    }

    /// A die that answers the device id's words 2 and 3 as `device_words` gives them, its cells laid in `order`.
    fn with_words(
        name: &'static str,
        set: Cmdset,
        jedec: NorJedec,
        device_words: Option<[u16; 2]>,
        order: CellOrder,
    ) -> Fx {
        let mut ctx = Ctx::new(name);
        // An unmodelled ID or CFI address is reported, not aborted; the tests assert on the counters.
        ctx.fx.set_fault_policy(FaultPolicy::Ones);
        let mut stores = Stores::new();
        let store = stores.add_zeroed("die", DIE_BYTES);
        let cfg = NorConfig {
            name,
            geom: geom_128m_top_boot(),
            cmdset: set,
            jedec,
            device_words,
            rcr_reset: 0x8000, // asynchronous read [S]
            t_program: 0,
            t_erase: 0,
            t_erase_small: 0,
            t_suspend: 0,
            suspended_program: false,
            master_per_tick: MASTER_PER_TICK,
            order,
        };
        let nor = Nor::new(cfg, &mut stores, store).unwrap();
        Fx {
            ctx,
            stores,
            store,
            nor,
        }
    }

    fn die(&self) -> &[u8] {
        self.stores.bytes(self.store)
    }

    fn die_mut(&mut self) -> &mut [u8] {
        self.stores.bytes_mut(self.store)
    }

    /// The access as the CPU binding makes it: hw_flash_read_id's pc and its 04.08 call site's lr.
    fn access(&self, off: u32, w: Width, k: AccessKind) -> Access {
        let ac = AccessCtx {
            origin: Origin {
                pc: 0x016E_2E04,
                lr: 0x013F_1626,
                mode: 0,
            },
            ..AccessCtx::harness(Time(self.ctx.now * MASTER_PER_TICK))
        };
        Access::new(&ac, AddrSpace::Data, off, w, k)
    }

    fn write_w(&mut self, off: u32, w: Width, v: u32) {
        let a = self.access(off, w, AccessKind::Write);
        let cb = self.ctx.fx.enter_callback(true);
        self.nor.write(&a, v, &mut self.stores, &mut self.ctx.fx);
        if self.ctx.fx.leave_callback(cb) {
            self.ctx.drain(&mut NullSink);
        }
    }

    fn read_w(&mut self, off: u32, w: Width) -> u32 {
        let a = self.access(off, w, AccessKind::Read);
        let cb = self.ctx.fx.enter_callback(false);
        let v = self.nor.read(&a, &self.stores, &mut self.ctx.fx);
        if self.ctx.fx.leave_callback(cb) {
            self.ctx.drain(&mut NullSink);
        }
        v
    }

    fn wr(&mut self, off: u32, v: u16) {
        self.write_w(off, Width::W16, u32::from(v));
    }

    fn rd(&mut self, off: u32) -> u16 {
        self.read_w(off, Width::W16) as u16
    }

    fn tick(&mut self, d: u64) {
        self.ctx.now += d;
    }

    fn amd_unlock(&mut self, base: u32, cmd: u16, cmd_at: u32) {
        self.wr(base + 0x0AAA, AMD_UNLOCK1);
        self.wr(base + 0x0554, AMD_UNLOCK2);
        self.wr(cmd_at, cmd);
    }

    /// The AMD erase command sequence, as RH-20 issues it (RAM 0x096E..0x09CA).
    fn amd_erase(&mut self, sector: u32) {
        self.amd_unlock(CMD_OFF, AMD_ERASE_SETUP, CMD_OFF + 0x0AAA);
        self.wr(CMD_OFF + 0x0AAA, AMD_UNLOCK1);
        self.wr(CMD_OFF + 0x1554, AMD_UNLOCK2);
        self.wr(sector, AMD_ERASE_SECTOR);
    }

    /// RH-20's own one-shot poll, RAM 0x081E: 0 done, 0xFF busy, 2 failed.
    fn amd_poll(&mut self, addr: u32, expect: u16) -> u8 {
        let v = self.rd(addr);
        if (v ^ expect) & DQ7 == 0 {
            return 0;
        }
        if v & DQ5 == 0 {
            return 0xFF;
        }
        if (self.rd(addr) ^ expect) & DQ7 == 0 { 0 } else { 2 }
    }

    fn dirty_chunks(&self) -> usize {
        self.stores.dirty(self.store).map_or(0, |d| d.chunks().count())
    }
}

/// The die's section over the fixture's die and store, the die laid erased (no base).
fn die_section(f: &mut Fx) -> NorDieSection<'_> {
    NorDieSection {
        nor: &mut f.nor,
        stores: &mut f.stores,
        base: None,
        base_bytes: 0,
    }
}

/// The die visit's round trip (the die laid erased, so the base is 0xFF): `a` saved, loaded into its twin `b`
/// consuming the section exactly, `b` saved again. The streams are byte-identical and every field of the state equal.
fn state_roundtrip(a: &mut Fx, b: &mut Fx) {
    round_trip_bytes("nor", &mut die_section(a), &mut die_section(b));
    // Every field the visit names as state or fact is equal (the name is wiring).
    let state = |n: &Nor| {
        let mut n = n.clone();
        n.cfg.name = "";
        format!("{n:?}")
    };
    assert_eq!(state(&a.nor), state(&b.nor), "the state differs after the restore");
}

#[test]
fn test_geometry() {
    let g = geom_128m_top_boot();
    // 128 Mbit, 16 MiB (RH-20 sysmod p.36 [C]; every 128-Mbit .fia row [C]).
    assert_eq!(g.total_bytes, 0x100_0000);
    assert_eq!(g.nregions, 2);
    assert_eq!(g.regions[0].sector_bytes, 0x1_0000);
    assert_eq!(g.regions[0].count, 255);
    assert_eq!(g.regions[1].first_off, 0x00FF_0000);
    assert_eq!(g.regions[1].sector_bytes, 0x2000);
    assert_eq!(g.regions[1].count, 8);
    assert_eq!(
        g.regions[0].sector_bytes * g.regions[0].count + g.regions[1].sector_bytes * g.regions[1].count,
        g.total_bytes
    );
    // The PMM page table replayed against the geometry: pages 0..7 are 8 KiB sector bases, pages 8..102 64 KiB ones.
    let pmm_lo = [
        0x00FF_C000u32,
        0x00FF_E000,
        0x00FF_0000,
        0x00FF_2000,
        0x00FF_4000,
        0x00FF_6000,
        0x00FF_8000,
        0x00FF_A000,
    ];
    for a in pmm_lo {
        assert_eq!(sector_of(&g, a), Some((a, 0x2000)));
    }
    for p in 0..95u32 {
        let a = 0x00A0_0000 + p * 0x1_0000;
        assert_eq!(sector_of(&g, a), Some((a, 0x1_0000)));
    }
    assert_eq!(sector_of(&g, 0x00FE_FFFF), Some((0x00FE_0000, 0x1_0000)));
    assert_eq!(sector_of(&g, 0x00FF_FFFF), Some((0x00FF_E000, 0x2000)));
    assert_eq!(sector_of(&g, 0x0100_0000), None);
    // The read-while-write banks: whole banks tile the die, every bank boundary is a sector boundary, and the code
    // never shares a bank with the PMM.
    assert_eq!(g.bank_bytes, 0x10_0000);
    assert_eq!(g.total_bytes % g.bank_bytes, 0);
    for b in (0..g.total_bytes).step_by(g.bank_bytes as usize) {
        assert_eq!(sector_of(&g, b).map(|s| s.0), Some(b));
    }
    assert!(0x7F_FFFF / g.bank_bytes < 0xA0_0000 / g.bank_bytes);
}

/// Every opcode pinned to its numeric value from the 04.08 image (a wrong opcode on both sides would otherwise go
/// unseen).
#[test]
fn test_opcodes_are_the_measured_ones() {
    assert_eq!(INTEL_READ_ARRAY, 0x00FF);
    assert_eq!(INTEL_READ_ID, 0x0090);
    assert_eq!(INTEL_CFI_QUERY, 0x0098);
    assert_eq!(INTEL_READ_STATUS, 0x0070);
    assert_eq!(INTEL_CLEAR_STATUS, 0x0050);
    assert_eq!(INTEL_ERASE_SETUP, 0x0020);
    assert_eq!(INTEL_CONFIRM, 0x00D0);
    assert_eq!(INTEL_PROGRAM1, 0x0040);
    assert_eq!(INTEL_PROGRAM2, 0x0010);
    assert_eq!(INTEL_WRITE_BUFFER, 0x00E8);
    assert_eq!(INTEL_SUSPEND, 0x00B0);
    assert_eq!(INTEL_LOCK_SETUP, 0x0060);
    assert_eq!(INTEL_LOCK_SET, 0x0001);
    assert_eq!(INTEL_LOCK_CLEAR, 0x00D0);
    assert_eq!(INTEL_SET_RCR, 0x0003);
    assert_eq!(AMD_UNLOCK1, 0x00AA);
    assert_eq!(AMD_UNLOCK2, 0x0055);
    assert_eq!(AMD_AUTOSELECT, 0x0090);
    assert_eq!(AMD_PROGRAM, 0x00A0);
    assert_eq!(AMD_ERASE_SETUP, 0x0080);
    assert_eq!(AMD_ERASE_SECTOR, 0x0030);
    assert_eq!(AMD_SUSPEND, 0x00B0);
    assert_eq!(AMD_RESET, 0x00F0);
    assert_eq!(AMD_SET_CFGREG, 0x00C0);
    assert_eq!(AMD_UNLOCK_ADDR1, 0x0555);
    assert_eq!(AMD_UNLOCK_ADDR2, 0x02AA);
    assert_eq!(AMD_CMD_MASK, 0x07FF);
    assert_eq!((0x1554u32 >> 1) & AMD_CMD_MASK, 0x02AA);
    assert_eq!((0xAAAAu32 >> 1) & AMD_CMD_MASK, 0x0555);
    assert_eq!((0x5554u32 >> 1) & AMD_CMD_MASK, 0x02AA);
    assert_eq!(DQ7, 0x0080);
    assert_eq!(DQ5, 0x0020);
    assert_eq!(SR_READY, 0x0080);
    assert_eq!(SR_ERASE_SUSP, 0x0040);
    assert_eq!(SR_VPP_LOW, 0x0008);
    assert_eq!(SR_LOCKED, 0x0002);
}

#[test]
fn test_erased_is_ones() {
    // Every hole of an erased die reads 0xFF, never 0x00.
    let mut f = Fx::new("nor.zero-is-wrong", Cmdset::Amd, MFR_SAMSUNG, 0x22F0, 0x00E4);
    assert_eq!(f.die()[0x2C], 0xFF, "the FAID hole");
    assert_eq!(f.die()[0x3A], 0xFF, "the PM-208 mirror");
    assert_eq!(f.rd(0x00A0_0000), 0xFFFF);
    assert_eq!(f.rd(DIE_BYTES as u32 - 2), 0xFFFF);
    // And after a real erase.
    f.wr(PARAM_SECTOR, 0x0000); // ignored: not a command
    assert_eq!(f.nor.erase_sector(&mut f.stores, PARAM_SECTOR), Ok(()));
    for i in (0..0x2000usize).step_by(0x400) {
        assert_eq!(f.die()[PARAM_SECTOR as usize + i], 0xFF);
    }
}

/// One JEDEC row of an accept table.
struct JedecRow {
    mfr: u16,
    dev: u16,
    ext: u16,
    set: Cmdset,
}

const fn row(mfr: u16, dev: u16, ext: u16, set: Cmdset) -> JedecRow {
    JedecRow { mfr, dev, ext, set }
}

/// 04.08's 32-row table at flash 0x016E0A14, the 128-Mbit rows plus the Intel 64-Mbit fallback \[C\].
const ROWS_0408: [JedecRow; 14] = [
    row(0x0089, 0x8876, 0x0001, Cmdset::Intel),
    row(0x0089, 0x8876, 0x0002, Cmdset::Intel),
    row(0x0089, 0x8874, 0x0002, Cmdset::Intel),
    row(0x0089, 0x8874, 0x0003, Cmdset::Intel),
    row(0x0089, 0x8874, 0x0098, Cmdset::Intel),
    row(0x00EC, 0x22F0, 0x0000, Cmdset::Amd),
    row(0x00EC, 0x22F0, 0x00E0, Cmdset::Amd),
    row(0x00EC, 0x22F0, 0x00E4, Cmdset::Amd),
    row(0x00EC, 0x22F0, 0x00E8, Cmdset::Amd),
    row(0x00EC, 0x22F0, 0x00F0, Cmdset::Amd),
    row(0x00EC, 0x22F0, 0x00F4, Cmdset::Amd),
    row(0x00EC, 0x22F0, 0x00F8, Cmdset::Amd),
    row(0x00EC, 0x22F8, 0x701D, Cmdset::Amd),
    row(0x00EC, 0x22F8, 0x7011, Cmdset::Amd),
];

/// 06.34's 12-row table at flash 0x017182B8: no Intel rows at all \[C\].
const ROWS_0634: [JedecRow; 12] = [
    row(0x0001, 0x007E, 0x7111, Cmdset::Amd),
    row(0x0001, 0x007E, 0x711D, Cmdset::Amd),
    row(0x0001, 0x007E, 0x711E, Cmdset::Amd),
    row(0x0001, 0x007E, 0x712E, Cmdset::Amd),
    row(0x0001, 0x007E, 0x712D, Cmdset::Amd),
    row(0x0001, 0x007E, 0x7121, Cmdset::Amd),
    row(0x00EC, 0x22F0, 0x00E4, Cmdset::Amd),
    row(0x00EC, 0x22F8, 0x701D, Cmdset::Amd),
    row(0x00EC, 0x22F8, 0x701E, Cmdset::Amd),
    row(0x00EC, 0x22F8, 0x7011, Cmdset::Amd),
    row(0x00EC, 0x22F8, 0x702C, Cmdset::Amd),
    row(0x00EC, 0x22F8, 0x7021, Cmdset::Amd),
];

fn probe_one_row(r: &JedecRow, build: &'static str) {
    let mut f = Fx::new(build, r.set, r.mfr, r.dev, r.ext);
    let now = f.ctx.now;
    let (found, got) = parts::probe_id(&mut f.nor, &mut f.stores, &mut f.ctx.fx, now, CMD_OFF);
    assert_eq!(found, 1, "the firmware's own read-ID must identify the die");
    assert_eq!((got.mfr, got.dev, got.ext), (r.mfr, r.dev, r.ext), "{build}");
    // The probe leaves the die in read array: the next thing the firmware does is execute out of it.
    assert_eq!(f.nor.mode, mode::ARRAY);
    assert_eq!(f.rd(0x100), 0xFFFF);
    // No unmodelled ID or CFI address was touched.
    assert_eq!(f.ctx.fx.counters().n_unknown_reads, 0);
    assert_eq!(f.ctx.fx.counters().n_unknown_writes, 0);
}

/// The boot's flash identity check: the reported (mfr, dev, ext) matches a row of each build's accept table, through
/// the firmware's probe.
#[test]
fn test_flash_id_accept_tables() {
    for r in &ROWS_0408 {
        probe_one_row(r, "rh20.04.08");
    }
    for r in &ROWS_0634 {
        probe_one_row(r, "rh20.06.34");
    }
}

/// The extended id is one of a candidate set: the same part reports any of them with no other difference.
#[test]
fn test_extended_id_is_a_parameter() {
    let cand = [0x701Du16, 0x7011, 0x701E, 0x702C, 0x7021];
    let mut fold = 0u64;
    for ext in cand {
        let mut f = Fx::new("nor.ext-candidate", Cmdset::Amd, 0x00EC, 0x22F8, ext);
        let now = f.ctx.now;
        let (found, got) = parts::probe_id(&mut f.nor, &mut f.stores, &mut f.ctx.fx, now, CMD_OFF);
        assert_eq!(found, 1);
        assert_eq!(got.ext, ext);
        assert_eq!(got.mfr, 0x00EC);
        assert_eq!(got.dev, 0x22F8);
        fold += f.ctx.fx.counters().n_unknown_reads + f.ctx.fx.counters().n_unknown_writes;
    }
    assert_eq!(fold, 0);
}

/// The device id's words 2 and 3, autoselect words `0x0E` and `0x0F`, which a part whose word 1 reads `xx7E` adds: a
/// die given them answers them beside words 0 to 3, on every 256-byte repeat of the plane; a die given none, as every
/// board's die so far, answers words 0 to 3 as before, and the two reach the discovery hook. Spansion's S29NS064J
/// answers `0001`/`277E`, then `2702`/`2700` (its datasheet's autoselect table) \[C\]. The words are configuration:
/// the die's section is the same with or without them.
#[test]
fn test_device_id_words_2_and_3_where_given() {
    let id = NorJedec {
        mfr: MFR_AMD,
        dev: 0x277E,
        ext: 0x0000,
    };
    let words = |f: &mut Fx, at: u32| -> Vec<u16> {
        f.amd_unlock(CMD_OFF, AMD_AUTOSELECT, CMD_OFF + 0x0AAA);
        let w = [0x00, 0x02, 0x04, 0x06, 0x1C, 0x1E]
            .iter()
            .map(|o| f.rd(at + o))
            .collect();
        f.wr(CMD_OFF, AMD_RESET);
        assert_eq!(f.nor.mode, mode::ARRAY);
        w
    };
    let given = Some([0x2702, 0x2700]);
    let mut wide = Fx::with_words("nor.wide", Cmdset::Amd, id, given, CellOrder::Le);
    let mut plain = Fx::with_words("nor.plain", Cmdset::Amd, id, None, CellOrder::Le);
    for at in [CMD_OFF, CMD_OFF + 0x100] {
        assert_eq!(words(&mut wide, at), [0x0001, 0x277E, 0x0000, 0x0000, 0x2702, 0x2700]);
        assert_eq!(words(&mut plain, at), [0x0001, 0x277E, 0x0000, 0x0000, 0xFFFF, 0xFFFF]);
    }
    assert_eq!(wide.ctx.fx.counters().n_unknown_reads, 0);
    assert_eq!(
        plain.ctx.fx.counters().n_unknown_reads,
        4,
        "words 0x0E and 0x0F reach the discovery hook"
    );

    // the same section with or without the words, after the same accesses
    let mut wide_twin = Fx::with_words("nor.wide", Cmdset::Amd, id, given, CellOrder::Le);
    let mut plain_twin = Fx::with_words("nor.plain", Cmdset::Amd, id, None, CellOrder::Le);
    let saved_wide = round_trip_bytes("nor", &mut die_section(&mut wide), &mut die_section(&mut wide_twin));
    let saved_plain = round_trip_bytes("nor", &mut die_section(&mut plain), &mut die_section(&mut plain_twin));
    assert_eq!(saved_wide, saved_plain);

    // a word between them still reaches the hook on the wide plane
    wide.amd_unlock(CMD_OFF, AMD_AUTOSELECT, CMD_OFF + 0x0AAA);
    assert_eq!(wide.rd(CMD_OFF + 0x1A), 0xFFFF);
    assert_eq!(wide.ctx.fx.counters().n_unknown_reads, 1);
    wide.wr(CMD_OFF, AMD_RESET);
}

/// The die's cell order: a little-endian die lays a programmed halfword low byte first, assembles a byte's lane and a
/// word's halves in that order, and its peek agrees; a big-endian die lays it high byte first.
#[test]
fn test_cell_order() {
    let id = NorJedec {
        mfr: MFR_SAMSUNG,
        dev: 0x22F8,
        ext: 0x001D,
    };
    for (order, laid) in [(CellOrder::Be, [0x12, 0x34]), (CellOrder::Le, [0x34, 0x12])] {
        let mut f = Fx::with_order("nor.order", Cmdset::Amd, id, order);
        f.die_mut()[..4].fill(0xFF);
        f.amd_unlock(0, AMD_PROGRAM, 0x0AAA);
        f.wr(0, 0x1234);
        f.amd_unlock(0, AMD_PROGRAM, 0x0AAA);
        f.wr(2, 0x5678);
        assert_eq!(f.die()[..2], laid, "{order:?}");
        assert_eq!(f.rd(0), 0x1234, "{order:?}");
        let (b0, b1) = (f.read_w(0, Width::W8), f.read_w(1, Width::W8));
        let word = f.read_w(0, Width::W32);
        let peeked = f.nor.peek(&f.stores, 0, Width::W32);
        match order {
            CellOrder::Be => assert_eq!((b0, b1, word), (0x12, 0x34, 0x1234_5678)),
            CellOrder::Le => assert_eq!((b0, b1, word), (0x34, 0x12, 0x5678_1234)),
        }
        assert_eq!(peeked, word, "{order:?}");
        // programming ANDs, in either order
        f.amd_unlock(0, AMD_PROGRAM, 0x0AAA);
        f.wr(0, 0x0F0F);
        assert_eq!(f.rd(0), 0x0204, "{order:?}");
    }
}

/// The TIKU EDGE firmware's identification (05.50's routine and its table, [`tiku`]) against the die its boards fit,
/// laid little-endian: the routine stores the triple the die answers and the match finds its row
/// (`00EC`/`22F8`/`001D`). Every Samsung row's triple finds its own row, a triple no row holds finds none (the
/// firmware's trap), and a die that answers nothing matches the all-zero row.
#[test]
fn test_tiku_edge_identification_finds_its_row() {
    let fitted = NorJedec {
        mfr: MFR_SAMSUNG,
        dev: 0x22F8,
        ext: 0x001D,
    };
    let mut f = Fx::with_order("nor.tiku", Cmdset::Amd, fitted, CellOrder::Le);
    // the image's first words: 05.50's reset vector is zero [C]
    f.die_mut()[..8].fill(0);
    let now = f.ctx.now;
    let (found, got) = tiku::identify(&mut f.nor, &mut f.stores, &mut f.ctx.fx, now, 0);
    assert_eq!((found, got), (1, fitted));
    assert_eq!(
        tiku::match_row(got).map(|i| tiku::ROWS_0550[i]),
        Some((0x00EC, 0x22F8, 0x001D))
    );
    assert_eq!(f.nor.mode, mode::ARRAY, "the routine leaves the die in read array");
    assert_eq!(f.rd(0), 0x0000);
    assert_eq!(f.ctx.fx.counters().n_unknown_reads, 0);
    assert_eq!(f.ctx.fx.counters().n_unknown_writes, 0);
    for (i, &(mfr, dev, ext)) in tiku::ROWS_0550.iter().enumerate().filter(|(_, r)| r.0 == MFR_SAMSUNG) {
        let id = NorJedec { mfr, dev, ext };
        let mut f = Fx::with_order("nor.tiku-row", Cmdset::Amd, id, CellOrder::Le);
        let now = f.ctx.now;
        let (_, got) = tiku::identify(&mut f.nor, &mut f.stores, &mut f.ctx.fx, now, 0);
        assert_eq!(tiku::match_row(got), Some(i), "{mfr:04X}:{dev:04X}:{ext:04X}");
    }
    // the UPP's A-die triple is no row of this table: the firmware would trap
    let upp = NorJedec {
        mfr: MFR_SAMSUNG,
        dev: 0x22F8,
        ext: 0x701D,
    };
    assert_eq!(tiku::match_row(upp), None);
    assert_eq!(tiku::match_row(NorJedec::default()), Some(tiku::ROWS_0550.len() - 1));
}

/// The TIKU EDGE firmware's program and erase (its routines in on-chip RAM, 05.50 RAM `0x0C1220E8` and `0x0C122198`):
/// the unlock at the bank's offset `+0xAAA` and `+0x1554`, `A0` and the word, or `80`, the unlock again and `30` at the
/// sector, then the poll. On the little-endian die the cells program low byte first and erase to ones.
#[test]
fn test_tiku_edge_program_and_erase() {
    let fitted = NorJedec {
        mfr: MFR_SAMSUNG,
        dev: 0x22F8,
        ext: 0x001D,
    };
    let mut f = Fx::with_order("nor.tiku-write", Cmdset::Amd, fitted, CellOrder::Le);
    let bank = MAIN_SECTOR & !0x000F_FFFF;
    let at = MAIN_SECTOR + 0x40;
    f.wr(bank + 0x0AAA, AMD_UNLOCK1);
    f.wr(bank + 0x1554, AMD_UNLOCK2);
    f.wr(bank + 0x0AAA, AMD_PROGRAM);
    f.wr(at, 0xBEEF);
    assert_eq!(f.amd_poll(at, 0xBEEF), 0, "the poll ends on the word programmed");
    assert_eq!(f.die()[at as usize..at as usize + 2], [0xEF, 0xBE]);
    assert_eq!(f.rd(at), 0xBEEF);
    f.wr(bank + 0x0AAA, AMD_UNLOCK1);
    f.wr(bank + 0x1554, AMD_UNLOCK2);
    f.wr(bank + 0x0AAA, AMD_ERASE_SETUP);
    f.wr(bank + 0x0AAA, AMD_UNLOCK1);
    f.wr(bank + 0x1554, AMD_UNLOCK2);
    f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR);
    assert_eq!(f.amd_poll(MAIN_SECTOR, 0xFFFF), 0, "the poll ends on the erased sector");
    assert_eq!(f.rd(at), 0xFFFF);
    assert_eq!(f.nor.mode, mode::ARRAY);
}

#[test]
fn test_nor_amd() {
    let mut f = Fx::new("nor.amd", Cmdset::Amd, MFR_SAMSUNG, 0x22F8, 0x701D);

    // --- 1. A bare 0x90 must do nothing: RH-20 probes Intel-style first (RAM 0x0654..0x066C) [C] ---
    f.wr(CMD_OFF, 0x00FF);
    f.wr(CMD_OFF, 0x00FF);
    f.wr(CMD_OFF, 0x0090);
    assert_eq!(
        f.rd(CMD_OFF),
        0xFFFF,
        "an unlocked 0x90 must leave an AMD die in read array"
    );
    assert_eq!(f.nor.mode, mode::ARRAY);

    // --- 2. Autoselect: 0xAA @ 0x555, 0x55 @ 0x2AA, 0x90 @ 0x555 ---
    f.amd_unlock(CMD_OFF, AMD_AUTOSELECT, CMD_OFF + 0x0AAA);
    assert_eq!(f.rd(CMD_OFF), 0x00EC);
    assert_eq!(f.rd(CMD_OFF + 2), 0x22F8);
    assert_eq!(f.rd(CMD_OFF + 4), 0x0000);
    assert_eq!(f.rd(CMD_OFF + 6), 0x701D);
    f.wr(CMD_OFF, AMD_RESET);
    assert_eq!(f.rd(CMD_OFF), 0xFFFF);

    // --- 3. The A[10:0] command-address mask ---
    let pairs = [
        (0x0AAAu32, 0x0554u32),
        (0x0AAA, 0x1554),
        (0xAAAA, 0x5554),
        (0x2AAA, 0x1554),
        (0x4AAA, 0x5554),
    ];
    for (a1, a2) in pairs {
        f.wr(CMD_OFF + a1, AMD_UNLOCK1);
        f.wr(CMD_OFF + a2, AMD_UNLOCK2);
        f.wr(CMD_OFF + a1, AMD_AUTOSELECT);
        assert_eq!(f.rd(CMD_OFF), 0x00EC, "every corpus unlock pair must reach autoselect");
        f.wr(CMD_OFF, AMD_RESET);
    }
    // A pair not congruent modulo A[10:0] is ignored: the mask is not a wildcard.
    f.wr(CMD_OFF + 0x0AAA, AMD_UNLOCK1);
    f.wr(CMD_OFF + 0x0556, AMD_UNLOCK2);
    f.wr(CMD_OFF + 0x0AAA, AMD_AUTOSELECT);
    assert_eq!(
        f.rd(CMD_OFF),
        0xFFFF,
        "a wrong second unlock address must abort the sequence"
    );

    // --- 4. Program: 0xA0 then the data, and bits only go 1 -> 0 ---
    f.wr(CMD_OFF, AMD_RESET);
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x40, 0x1234);
    assert_eq!(f.rd(MAIN_SECTOR + 0x40), 0x1234);
    assert_eq!(f.nor.n_program, 1);
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x40, 0x00FF);
    assert_eq!(f.rd(MAIN_SECTOR + 0x40), 0x0034, "programming can only CLEAR bits");

    // --- 5. DQ7 / DQ6 status polling during a program ---
    f.nor.cfg.t_program = 100;
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x60, 0x0000);
    let s0 = f.rd(MAIN_SECTOR + 0x60);
    let s1 = f.rd(MAIN_SECTOR + 0x60);
    assert_eq!(s0 & DQ7, DQ7, "DQ7 reads back the complement of the data");
    assert_eq!(s0 ^ s1, DQ6, "DQ6 toggles on every read, and only DQ6");
    assert_eq!(s0 & DQ5, 0);
    f.tick(100);
    assert_eq!(
        f.rd(MAIN_SECTOR + 0x60),
        0x0000,
        "the array reappears with no reset command"
    );
    f.nor.cfg.t_program = 0;

    // --- 6. DQ5, and the firmware's own failure verdict ---
    f.nor.cfg.t_program = 10;
    f.nor.fault = fault::PROGRAM;
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x80, 0x0000);
    f.tick(50);
    let s = f.rd(MAIN_SECTOR + 0x80);
    assert_eq!(s & DQ5, DQ5, "a failed algorithm asserts DQ5");
    assert_eq!(s & DQ7, DQ7, "and DQ7 stays complemented (RAM 0x0854)");
    f.nor.fault = fault::NONE;
    f.wr(CMD_OFF, AMD_RESET); // latched until reset
    assert_eq!(f.nor.op, op::NONE);
    f.nor.cfg.t_program = 0;

    // --- 7. Sector erase, and the 0xFE0000 / 0xFF0000 boundary ---
    for a in (MAIN_SECTOR..MAIN_SECTOR + 0x1_0000).step_by(0x1000) {
        f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
        f.wr(a, 0x5A5A);
    }
    for a in (PARAM_SECTOR..PARAM_SECTOR + 0x4000).step_by(0x800) {
        f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
        f.wr(a, 0xA5A5);
    }
    assert_eq!(f.rd(MAIN_SECTOR + 0xF000), 0x5A5A);
    assert_eq!(f.rd(PARAM_SECTOR), 0xA5A5);
    f.amd_unlock(CMD_OFF, AMD_ERASE_SETUP, CMD_OFF + 0x0AAA);
    f.wr(CMD_OFF + 0x0AAA, AMD_UNLOCK1);
    f.wr(CMD_OFF + 0x1554, AMD_UNLOCK2);
    f.wr(MAIN_SECTOR + 0x1234, AMD_ERASE_SECTOR);
    assert_eq!(f.nor.n_erase, 1);
    assert_eq!(f.rd(MAIN_SECTOR), 0xFFFF, "the 64 KiB sector erased");
    assert_eq!(f.rd(MAIN_SECTOR + 0xFFFE), 0xFFFF);
    assert_eq!(
        f.rd(PARAM_SECTOR),
        0xA5A5,
        "an adjacent 8 KiB sector must not be touched"
    );
    assert_eq!(f.rd(PARAM_SECTOR + 0x1FFE), 0xFFFF);
    // The reverse: erasing the 8 KiB sector leaves both neighbours alone.
    assert_eq!(f.nor.erase_sector(&mut f.stores, MAIN_SECTOR), Ok(()));
    assert_eq!(f.nor.erase_sector(&mut f.stores, PARAM_SECTOR + 0x2000), Ok(()));
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0xFFFE, 0x1111);
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(PARAM_SECTOR + 0x2000, 0x2222);
    assert_eq!(f.rd(MAIN_SECTOR + 0xFFFE), 0x1111);
    assert_eq!(f.rd(PARAM_SECTOR + 0x2000), 0x2222);
    f.amd_unlock(CMD_OFF, AMD_ERASE_SETUP, CMD_OFF + 0x0AAA);
    f.wr(CMD_OFF + 0x0AAA, AMD_UNLOCK1);
    f.wr(CMD_OFF + 0x0554, AMD_UNLOCK2);
    f.wr(PARAM_SECTOR, AMD_ERASE_SECTOR);
    assert_eq!(f.rd(PARAM_SECTOR), 0xFFFF);
    assert_eq!(f.rd(MAIN_SECTOR + 0xFFFE), 0x1111, "no spill down");
    assert_eq!(f.rd(PARAM_SECTOR + 0x2000), 0x2222, "nor up");

    // --- 8. Erase suspend / resume (RAM 0x09D4..0x09FE) [C] ---
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x20, 0x0F0F);
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(PARAM_SECTOR + 0x20, 0x0BAD);
    f.nor.cfg.t_erase = 1000;
    f.amd_unlock(CMD_OFF, AMD_ERASE_SETUP, CMD_OFF + 0x0AAA);
    f.wr(CMD_OFF + 0x0AAA, AMD_UNLOCK1);
    f.wr(CMD_OFF + 0x1554, AMD_UNLOCK2);
    f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR);
    f.tick(100);
    assert_eq!(
        f.rd(MAIN_SECTOR) & DQ7,
        0,
        "mid-erase, DQ7 reads 0 against the expected 0xFFFF"
    );
    f.wr(MAIN_SECTOR, AMD_SUSPEND);
    assert_eq!(f.nor.n_suspend, 1);
    assert_eq!(
        f.rd(PARAM_SECTOR + 0x20),
        0x0BAD,
        "a suspended erase makes other sectors readable"
    );
    let s0 = f.rd(MAIN_SECTOR);
    let s1 = f.rd(MAIN_SECTOR);
    assert_eq!(s0 & DQ7, DQ7, "erase-suspend read of the suspended sector: DQ7 = 1");
    assert_eq!(s0 ^ s1, DQ2, "only DQ2 toggles; DQ6 is held while suspended");
    f.tick(100_000);
    assert!(
        f.nor.op == op::ERASE && f.nor.suspended,
        "a suspended erase does not finish on its own"
    );
    assert_eq!(f.rd(MAIN_SECTOR) & DQ7, DQ7);
    f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR); // resume
    assert_eq!(f.nor.n_resume, 1);
    assert_eq!(f.rd(MAIN_SECTOR) & DQ7, 0, "busy again right after the resume");
    // 100 of the 1000 ticks ran before the suspend: 900 are owed, not 1000.
    f.tick(899);
    assert_eq!(f.rd(MAIN_SECTOR) & DQ7, 0);
    f.tick(1);
    assert_eq!(f.rd(MAIN_SECTOR), 0xFFFF);
    assert_eq!(f.rd(MAIN_SECTOR + 0x20), 0xFFFF);
    f.nor.cfg.t_erase = 0;

    // --- 9. The configuration register: asynchronous at reset, burst only after its write ---
    assert!(!f.nor.burst_configured, "reset state is asynchronous read");
    f.amd_unlock(CMD_OFF, AMD_SET_CFGREG, CMD_OFF + 0x4AAA);
    assert!(f.nor.burst_configured);
    assert_eq!(f.nor.n_cfgreg_writes, 1);
    assert_eq!(f.nor.cfgreg_word, (CMD_OFF + 0x4AAA) >> 1);

    // --- 10. Width and hygiene ---
    f.write_w(MAIN_SECTOR, Width::W8, 0xAA);
    f.write_w(MAIN_SECTOR, Width::W32, 0xAAAA_AAAA);
    assert_eq!(f.nor.n_bad_width, 2, "the EBUS decodes CS0 as a 16-bit port");
    assert_eq!(
        f.read_w(MAIN_SECTOR, Width::W32),
        0xFFFF_FFFF,
        "two halfword cycles, big-endian"
    );
    // peek must not perturb: it never toggles DQ6 and never leaves a mode.
    f.amd_unlock(CMD_OFF, AMD_AUTOSELECT, CMD_OFF + 0x0AAA);
    assert_eq!(f.nor.peek(&f.stores, CMD_OFF, Width::W16), 0xFFFF);
    assert_eq!(f.nor.mode, mode::ID);
    f.wr(CMD_OFF, AMD_RESET);

    assert_eq!(f.ctx.fx.counters().n_unknown_reads, 0);
    assert_eq!(f.ctx.fx.counters().n_unknown_writes, 0);
    // The bracket drained every time, and this model never posts: no interrupt line, no peer.
    assert_eq!(f.ctx.fx.counters().n_defer_posted, 0);
    assert!(!f.ctx.fx.in_callback());
}

#[test]
fn test_nor_intel() {
    let mut f = Fx::new("nor.intel", Cmdset::Intel, MFR_INTEL, 0x8876, 0x0002);

    // --- 1. Read identifier: 0x90, words 0/1, and the RCR at word 5 ---
    f.wr(CMD_OFF, INTEL_READ_ID);
    assert_eq!(f.rd(CMD_OFF), 0x0089);
    assert_eq!(f.rd(CMD_OFF + 2), 0x8876);
    assert_eq!(f.rd(CMD_OFF + 10), 0x8000);
    // Words 2..4 are not modelled: the discovery hook reports them.
    let before = f.ctx.fx.counters().n_unknown_reads;
    let _ = f.rd(CMD_OFF + 4);
    assert_eq!(
        f.ctx.fx.counters().n_unknown_reads,
        before + 1,
        "an unmodelled read-id word must reach the discovery hook"
    );
    f.ctx.fx.counters_mut().n_unknown_reads = before;
    f.wr(CMD_OFF, INTEL_READ_ARRAY);
    assert_eq!(f.rd(CMD_OFF), 0xFFFF);

    // --- 2. The CFI query (RAM 0x068C) [C] ---
    f.wr(CMD_OFF, INTEL_CFI_QUERY);
    assert_eq!(f.rd(CMD_OFF + 0x20), 0x0051);
    assert_eq!(f.rd(CMD_OFF + 0x22), 0x0052);
    assert_eq!(f.rd(CMD_OFF + 0x24), 0x0059);
    assert_eq!(f.rd(CMD_OFF + 0x26), CFI_PRI_INTEL);
    let p = u32::from(f.rd(CMD_OFF + 0x2A)) | (u32::from(f.rd(CMD_OFF + 0x2C)) << 8);
    let q = CMD_OFF + 2 * p;
    assert_eq!(p, CFI_PRI_WORD);
    assert_eq!(f.rd(q), 0x0050);
    assert_eq!(f.rd(q + 2), 0x0052);
    assert_eq!(f.rd(q + 4), 0x0049);
    assert_eq!(f.rd(q + 0x7A), 0x0002, "+0x3D words: the extended id");
    // The geometry through CFI: 2 regions, 255 x 64 KiB then 8 x 8 KiB, 2^0x18.
    assert_eq!(f.rd(CMD_OFF + 0x4E), 0x0018);
    assert_eq!(f.rd(CMD_OFF + 0x58), 0x0002);
    assert_eq!(f.rd(CMD_OFF + 0x5A), 0x00FE);
    assert_eq!(f.rd(CMD_OFF + 0x5C), 0x0000);
    assert_eq!(f.rd(CMD_OFF + 0x5E), 0x0000);
    assert_eq!(f.rd(CMD_OFF + 0x60), 0x0001);
    assert_eq!(f.rd(CMD_OFF + 0x62), 0x0007);
    assert_eq!(f.rd(CMD_OFF + 0x66), 0x0020);
    f.wr(CMD_OFF, INTEL_READ_ARRAY);

    // --- 3. Program: 0x40 then the data; status is driven automatically ---
    f.wr(MAIN_SECTOR + 0x10, INTEL_PROGRAM1);
    f.wr(MAIN_SECTOR + 0x10, 0xBEEF);
    assert_eq!(f.nor.n_program, 1);
    assert_eq!(
        f.nor.mode,
        mode::STATUS,
        "status on the bus as soon as a program starts"
    );
    assert_eq!(f.rd(MAIN_SECTOR + 0x10), SR_READY);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(MAIN_SECTOR + 0x10), 0xBEEF);
    f.wr(MAIN_SECTOR + 0x12, INTEL_PROGRAM2);
    f.wr(MAIN_SECTOR + 0x12, 0x00FF);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(MAIN_SECTOR + 0x12), 0x00FF);
    // Buffered programming (RAM 0x0C48) [C].
    f.wr(MAIN_SECTOR + 0x100, INTEL_WRITE_BUFFER);
    f.wr(MAIN_SECTOR + 0x100, 0x0003); // 4 words: N - 1
    f.wr(MAIN_SECTOR + 0x100, 0x1111);
    f.wr(MAIN_SECTOR + 0x102, 0x2222);
    f.wr(MAIN_SECTOR + 0x104, 0x3333);
    f.wr(MAIN_SECTOR + 0x106, 0x4444);
    f.wr(MAIN_SECTOR + 0x100, INTEL_CONFIRM);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(MAIN_SECTOR + 0x100), 0x1111);
    assert_eq!(f.rd(MAIN_SECTOR + 0x106), 0x4444);

    // --- 4. The status register, decoded as RH-20 decodes it (RAM 0x0BB0) [C] ---
    assert_eq!(SR_ERROR_MASK, 0x003A);
    assert_eq!(SR_ERASE_ERR | SR_PROGRAM_ERR | SR_VPP_LOW | SR_LOCKED, SR_ERROR_MASK);
    f.nor.cfg.t_program = 50;
    f.nor.fault = fault::VPP;
    f.wr(MAIN_SECTOR + 0x20, INTEL_PROGRAM1);
    f.wr(MAIN_SECTOR + 0x20, 0x0000);
    assert_eq!(
        f.rd(MAIN_SECTOR + 0x20) & SR_READY,
        0,
        "SR.7 is clear while the state machine runs"
    );
    f.tick(50);
    let sr = f.rd(MAIN_SECTOR + 0x20);
    assert_eq!(sr & SR_READY, SR_READY);
    assert_eq!(sr & SR_ERROR_MASK, SR_VPP_LOW);
    assert_eq!(
        f.rd(MAIN_SECTOR + 0x20) & SR_VPP_LOW,
        SR_VPP_LOW,
        "the error latches until 0x50"
    );
    f.wr(MAIN_SECTOR, INTEL_CLEAR_STATUS);
    assert_eq!(f.rd(MAIN_SECTOR) & SR_ERROR_MASK, 0);
    f.nor.fault = fault::NONE;
    f.nor.cfg.t_program = 0;

    // --- 5. Block erase 0x20/0xD0, and the sector boundary ---
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    f.wr(PARAM_SECTOR + 0x40, INTEL_PROGRAM1);
    f.wr(PARAM_SECTOR + 0x40, 0xC0DE);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(PARAM_SECTOR + 0x40), 0xC0DE);
    f.wr(MAIN_SECTOR, INTEL_ERASE_SETUP);
    f.wr(MAIN_SECTOR, INTEL_CONFIRM);
    assert_eq!(f.rd(MAIN_SECTOR), SR_READY);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(MAIN_SECTOR + 0x10), 0xFFFF);
    assert_eq!(f.rd(MAIN_SECTOR + 0xFFFE), 0xFFFF);
    assert_eq!(
        f.rd(PARAM_SECTOR + 0x40),
        0xC0DE,
        "a 64 KiB erase must not reach the 8 KiB sector"
    );
    // A setup with no confirm is a command-sequence error: SR.5 AND SR.4.
    f.wr(MAIN_SECTOR, INTEL_ERASE_SETUP);
    f.wr(MAIN_SECTOR, 0x0000);
    assert_eq!(f.rd(MAIN_SECTOR) & SR_ERROR_MASK, SR_ERASE_ERR | SR_PROGRAM_ERR);
    f.wr(MAIN_SECTOR, INTEL_CLEAR_STATUS);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);

    // --- 6. Erase suspend / resume, in RH-20's order (RAM 0x0E0C..0x0E4C) [C] ---
    f.wr(PARAM_SECTOR + 0x60, INTEL_PROGRAM1);
    f.wr(PARAM_SECTOR + 0x60, 0x600D);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    f.nor.cfg.t_erase = 1000;
    f.wr(MAIN_SECTOR, INTEL_ERASE_SETUP);
    f.wr(MAIN_SECTOR, INTEL_CONFIRM);
    f.tick(10);
    assert_eq!(f.rd(MAIN_SECTOR) & SR_READY, 0);
    f.wr(MAIN_SECTOR, INTEL_SUSPEND);
    f.wr(MAIN_SECTOR, INTEL_READ_STATUS);
    let sr = f.rd(MAIN_SECTOR);
    assert_eq!(sr & SR_READY, SR_READY, "suspend completes: SR.7 goes high");
    assert_eq!(
        sr & SR_ERASE_SUSP,
        SR_ERASE_SUSP,
        "and SR.6 says SUSPENDED (RAM 0x0E22)"
    );
    assert_eq!(f.nor.n_suspend, 1);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(PARAM_SECTOR + 0x60), 0x600D, "another block reads as the array");
    f.tick(100_000);
    assert_eq!(
        f.rd(PARAM_SECTOR + 0x60),
        0x600D,
        "a suspended erase never resumes by itself"
    );
    f.wr(MAIN_SECTOR, INTEL_CONFIRM); // resume
    f.wr(MAIN_SECTOR, INTEL_READ_STATUS);
    assert_eq!(f.nor.n_resume, 1);
    assert_eq!(f.rd(MAIN_SECTOR) & SR_READY, 0);
    f.tick(1000);
    assert_eq!(f.rd(MAIN_SECTOR) & SR_READY, SR_READY);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(MAIN_SECTOR), 0xFFFF);
    assert_eq!(f.rd(PARAM_SECTOR + 0x60), 0x600D);
    f.nor.cfg.t_erase = 0;

    // --- 7. The Intel configuration-register script, verbatim [C] ---
    assert!(!f.nor.burst_configured);
    f.wr(0x0000_319E, INTEL_LOCK_SETUP);
    f.wr(0x0000_319E, INTEL_SET_RCR);
    assert!(f.nor.burst_configured);
    assert_eq!(f.nor.cfgreg_word, 0x0000_18CF);
    assert_eq!(f.nor.n_cfgreg_writes, 1);
    f.wr(0x0060_0000, INTEL_LOCK_SETUP);
    f.wr(0x0060_0000, INTEL_LOCK_CLEAR);
    f.wr(0x0060_0000, INTEL_READ_ARRAY);
    f.wr(0x0060_0000, INTEL_LOCK_SETUP);
    f.wr(0x0060_0000, INTEL_LOCK_SET);
    f.wr(0x0060_0000, INTEL_READ_ARRAY);
    assert_eq!(
        f.nor.n_ignored_cmd, 0,
        "every cycle of RH-20's own Intel script is recognised"
    );
    assert_eq!(f.rd(0x0060_0000), 0xFFFF);

    // --- 8. A reset does not erase the die ---
    f.nor.reset();
    assert_eq!(f.rd(PARAM_SECTOR + 0x60), 0x600D, "flash survives a power cycle");
    assert!(
        !f.nor.burst_configured,
        "the configuration register returns to asynchronous read"
    );
    assert_eq!(f.nor.rcr, 0x8000);

    assert_eq!(f.ctx.fx.counters().n_unknown_writes, 0);
    assert_eq!(f.ctx.fx.counters().n_defer_posted, 0);
}

/// The Intel set on a part with banks: a command moves the read mode of the bank it addresses, and no other.
#[test]
fn test_nor_intel_banks() {
    let mut f = Fx::new("nor.banks", Cmdset::Intel, MFR_INTEL, 0x8876, 0x0002);
    assert!(PARAM_SECTOR / f.nor.cfg.geom.bank_bytes == MAIN_SECTOR / f.nor.cfg.geom.bank_bytes);
    f.die_mut()[0] = 0x47;
    f.die_mut()[1] = 0x00;

    // --- 1. A program: its bank answers status to the end and past it; the code's bank reads the array throughout ---
    f.nor.cfg.t_program = 50;
    f.wr(MAIN_SECTOR + 0x10, INTEL_PROGRAM1);
    f.wr(MAIN_SECTOR + 0x10, 0xBEEF);
    assert_eq!(f.rd(0x0), 0x4700);
    assert!(f.nor.reads_array(0x0, f.ctx.now));
    assert_eq!(f.rd(MAIN_SECTOR + 0x10) & SR_READY, 0);
    f.tick(50);
    assert_eq!(f.rd(MAIN_SECTOR + 0x10), SR_READY);
    assert_eq!(f.nor.op, op::NONE, "the operation has ended");
    assert_eq!(f.rd(PARAM_SECTOR), SR_READY, "the bank's other sectors, too");
    assert!(!f.nor.reads_array(PARAM_SECTOR, f.ctx.now));
    assert_eq!(f.rd(0x0), 0x4700, "the code's bank never left the array");
    assert!(f.nor.reads_array(0x0, f.ctx.now));

    // --- 2. Read identifier in another bank, then its read array: the first bank stays in status ---
    f.wr(CMD_OFF, INTEL_READ_ID);
    assert_eq!(f.rd(CMD_OFF), MFR_INTEL);
    assert_eq!(f.rd(MAIN_SECTOR + 0x10), SR_READY);
    f.wr(CMD_OFF, INTEL_READ_ARRAY);
    assert_eq!(f.rd(CMD_OFF), 0xFFFF);
    assert_eq!(f.rd(MAIN_SECTOR + 0x10), SR_READY);
    f.wr(MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(MAIN_SECTOR + 0x10), 0xBEEF);
    assert_eq!(f.nor.bank_modes, 0);

    // --- 3. A bank in read identifier answers so while another bank works ---
    f.wr(CMD_OFF, INTEL_READ_ID);
    f.wr(MAIN_SECTOR + 0x12, INTEL_PROGRAM1);
    f.wr(MAIN_SECTOR + 0x12, 0x1234);
    assert_eq!(f.rd(CMD_OFF), MFR_INTEL);
    assert!(!f.nor.reads_array(CMD_OFF, f.ctx.now));
    f.tick(50);

    // --- 4. The modes are state, and a reset drops them ---
    let mut g = Fx::new("nor.banks-b", Cmdset::Intel, MFR_INTEL, 0x8876, 0x0002);
    g.nor.cfg.t_program = 50;
    g.ctx.now = f.ctx.now;
    assert!(f.nor.bank_modes != 0);
    state_roundtrip(&mut f, &mut g);
    assert_eq!(g.rd(CMD_OFF), MFR_INTEL);
    assert_eq!(g.rd(MAIN_SECTOR), SR_READY);
    f.nor.reset();
    assert_eq!(f.nor.bank_modes, 0);
    assert_eq!(f.rd(MAIN_SECTOR + 0x12), 0x1234);

    // --- 5. A one-bank part answers as a whole ---
    f.nor.cfg.geom.bank_bytes = 0;
    f.wr(MAIN_SECTOR + 0x14, INTEL_PROGRAM1);
    f.wr(MAIN_SECTOR + 0x14, 0x0001);
    f.tick(50);
    assert_eq!(f.rd(0x0), SR_READY);
    assert!(!f.nor.reads_array(0x0, f.ctx.now));
    f.wr(0x0, INTEL_READ_ARRAY);
    assert_eq!(f.rd(MAIN_SECTOR + 0x14), 0x0001);
    assert_eq!(f.nor.bank_modes, 0);
}

#[test]
fn test_nor_timing() {
    // --- 1. The part's times become ticks, rounded up ---
    let t = NorTiming::ticks(Some(&TIMING_1V8_BURST_128M), 26_000_000);
    assert_eq!(t.program, 299, "11.5 us at 26 MHz");
    assert_eq!(t.erase, 18_200_000, "0.7 s, 32 Kword");
    assert_eq!(t.erase_small, 5_200_000, "0.2 s, 4 Kword");
    assert_eq!(t.suspend, 520, "20 us");
    assert_eq!(
        NorTiming::ticks(Some(&TIMING_1V8_BURST_128M), 1000).program,
        1,
        "a nonzero time never rounds down to zero ticks"
    );
    let z = NorTiming::ticks(None, 26_000_000);
    assert!(z.program == 0 && z.erase == 0 && z.erase_small == 0 && z.suspend == 0);

    let mut f = Fx::new("nor-timing", Cmdset::Amd, MFR_SAMSUNG, 0x22F0, 0x00E4);

    // --- 2. A program is busy for t_program -- in its own bank only ---
    f.die_mut()[0] = 0x47; // `bx r0`, the veneer
    f.die_mut()[1] = 0x00;
    f.nor.cfg.t_program = 260;
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x10, 0x1234);
    assert!(
        f.nor.reads_array(0x0, f.ctx.now),
        "read-while-write: the code's bank reads the array"
    );
    assert_eq!(f.rd(0x0), 0x4700, "a data read, too");
    assert_eq!(f.rd(0x0), 0x4700, "...and it is steady");
    assert!(
        !f.nor.reads_array(0xF0_0000, f.ctx.now),
        "the programming bank answers status"
    );
    assert!(!f.nor.reads_array(MAIN_SECTOR + 0x10, f.ctx.now));
    assert!(f.nor.reads_array(0xEF_FFFE, f.ctx.now));
    let mut polls = 0u32;
    while f.amd_poll(MAIN_SECTOR + 0x10, 0x1234) == 0xFF && polls < 1000 {
        polls += 1;
        f.tick(1);
    }
    assert_eq!(polls, 260);
    assert!(f.nor.reads_array(0x0, f.ctx.now));
    assert!(f.nor.reads_array(MAIN_SECTOR + 0x10, f.ctx.now));
    assert_eq!(f.nor.t_busy_program, 260);
    // A one-bank part answers status everywhere while it works.
    let banks = f.nor.cfg.geom.bank_bytes;
    f.nor.cfg.geom.bank_bytes = 0;
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x14, 0x1234);
    assert!(!f.nor.reads_array(0x0, f.ctx.now));
    assert!(f.rd(0x0) != 0x4700);
    f.tick(260);
    assert_eq!(f.amd_poll(MAIN_SECTOR + 0x14, 0x1234), 0);
    f.nor.cfg.geom.bank_bytes = banks;
    f.nor.cfg.t_program = 0;

    // --- 3. hw_pmm_read's toggle test sees a busy die (0x0134C70C) ---
    f.nor.cfg.t_program = 50;
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(MAIN_SECTOR + 0x12, 0x5678);
    let (x, y) = (f.rd(MAIN_SECTOR + 0x400), f.rd(MAIN_SECTOR + 0x400));
    assert!(x != y);
    f.tick(50);
    let (x, y) = (f.rd(MAIN_SECTOR + 0x400), f.rd(MAIN_SECTOR + 0x400));
    assert_eq!(x, y);
    f.nor.cfg.t_program = 0;

    // --- 4. Erase times follow the sector size ---
    f.nor.cfg.t_erase = 1000;
    f.nor.cfg.t_erase_small = 400;
    f.amd_erase(PARAM_SECTOR);
    assert_eq!(f.nor.busy_until - f.ctx.now, 400);
    f.tick(400);
    assert_eq!(f.amd_poll(PARAM_SECTOR, 0xFFFF), 0);
    f.amd_erase(MAIN_SECTOR);
    assert_eq!(f.nor.busy_until - f.ctx.now, 1000);
    // A running erase: DQ7 = 0, DQ3 = 1, DQ6 toggles everywhere, DQ2 only in the erasing sector.
    let (a0, a1) = (f.rd(MAIN_SECTOR), f.rd(MAIN_SECTOR));
    assert_eq!(a0 & (DQ7 | DQ3), DQ3);
    assert_eq!(a0 ^ a1, DQ6 | DQ2);
    let (b0, b1) = (f.rd(PARAM_SECTOR), f.rd(PARAM_SECTOR));
    assert_eq!(b0 ^ b1, DQ6);

    // --- 5. The suspend latency: busy until it has passed ---
    f.nor.cfg.t_suspend = 20;
    f.tick(100); // 900 owed
    f.wr(MAIN_SECTOR, AMD_SUSPEND);
    assert_eq!(f.amd_poll(MAIN_SECTOR, 0xFFFF), 0xFF);
    assert!(
        !f.nor.reads_array(PARAM_SECTOR, f.ctx.now),
        "within the latency the erase is still running"
    );
    f.tick(19);
    assert_eq!(f.amd_poll(MAIN_SECTOR, 0xFFFF), 0xFF);
    f.tick(1);
    assert_eq!(
        f.amd_poll(MAIN_SECTOR, 0xFFFF),
        0,
        "once suspended, RH-20's poll against 0xFFFF matches"
    );
    assert!(f.nor.reads_array(PARAM_SECTOR, f.ctx.now));
    assert!(!f.nor.reads_array(MAIN_SECTOR + 0x100, f.ctx.now));
    assert_eq!(f.nor.erase_left, 880, "the erase ran on through the latency");

    // --- 6. Progress survives suspend/resume at RH-20's cadence ---
    let mut cycles = 0u32;
    f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR); // resume
    while f.amd_poll(MAIN_SECTOR, 0xFFFF) == 0xFF && cycles < 100 {
        f.tick(100); // runs
        if f.amd_poll(MAIN_SECTOR, 0xFFFF) == 0 {
            break;
        }
        f.wr(MAIN_SECTOR, AMD_SUSPEND);
        while f.amd_poll(MAIN_SECTOR, 0xFFFF) == 0xFF {
            f.tick(1); // 20
        }
        f.tick(1000); // serve
        f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR); // resume
        cycles += 1;
    }
    assert!(
        (7..=8).contains(&cycles),
        "880 ticks owed, ~120 run per suspend cycle: seven or eight cycles, got {cycles}"
    );
    assert_eq!(f.nor.op, op::NONE);

    // --- 7. A suspend that comes too late: the erase just finishes ---
    f.amd_erase(MAIN_SECTOR);
    f.tick(990); // 10 left, latency 20
    let late0 = f.nor.n_suspend_late;
    f.wr(MAIN_SECTOR, AMD_SUSPEND);
    assert_eq!(f.nor.n_suspend_late, late0 + 1);
    assert!(!f.nor.suspended);
    f.tick(10);
    assert_eq!(f.amd_poll(MAIN_SECTOR, 0xFFFF), 0);
    let ign = f.nor.n_ignored_cmd;
    f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR); // RH-20's 0x30
    assert!(
        f.nor.n_ignored_cmd == ign + 1 && f.nor.op == op::NONE,
        "the resume lands on an idle die and is ignored"
    );

    // --- 8. Intel: SR.7 low through the latency; a late suspend leaves SR.6 clear (RAM 0x0E22) ---
    let mut g = Fx::new("nor-timing-intel", Cmdset::Intel, MFR_INTEL, 0x8876, 0x0001);
    g.nor.cfg.t_erase = 1000;
    g.nor.cfg.t_suspend = 20;
    g.wr(MAIN_SECTOR, INTEL_ERASE_SETUP);
    g.wr(MAIN_SECTOR, INTEL_CONFIRM);
    g.tick(100);
    g.wr(MAIN_SECTOR, INTEL_SUSPEND);
    assert_eq!(g.rd(MAIN_SECTOR) & SR_READY, 0);
    g.tick(20);
    assert_eq!(g.rd(MAIN_SECTOR) & (SR_READY | SR_ERASE_SUSP), SR_READY | SR_ERASE_SUSP);
    g.wr(MAIN_SECTOR, INTEL_CONFIRM); // resume
    g.tick(870); // 880 owed
    assert_eq!(g.rd(MAIN_SECTOR) & SR_READY, 0);
    g.tick(5); // 5 left
    g.wr(MAIN_SECTOR, INTEL_SUSPEND); // too late
    g.tick(20);
    let sr = g.rd(MAIN_SECTOR);
    assert!(
        sr & SR_READY != 0 && sr & SR_ERASE_SUSP == 0,
        "SR.7 set with SR.6 clear: it had finished"
    );
}

/// The die's next edge, which the MCU's wait loop over the poll skips to: a running operation's end or a suspend's
/// taking effect; none when idle, suspended or failed. A status read before it moves only the toggle bits, and the
/// edge stays put.
#[test]
fn test_nor_next_edge() {
    let mut f = Fx::new("nor-edge", Cmdset::Amd, MFR_SAMSUNG, 0x22F0, 0x00E4);
    assert_eq!(f.nor.next_edge(f.ctx.now), None, "an idle die");
    f.nor.cfg.t_erase = 1000;
    f.nor.cfg.t_suspend = 20;
    f.amd_erase(MAIN_SECTOR);
    let end = f.ctx.now + 1000;
    for _ in 0..10 {
        assert_eq!(f.nor.next_edge(f.ctx.now), Some(end), "the erase's end");
        let (mode0, op0) = (f.nor.mode, f.nor.op);
        let _ = f.rd(MAIN_SECTOR);
        assert_eq!(
            (f.nor.mode, f.nor.op),
            (mode0, op0),
            "a status read moves the toggle bits alone"
        );
        f.tick(1);
    }
    f.wr(MAIN_SECTOR, AMD_SUSPEND);
    let at = f.ctx.now + 20;
    assert_eq!(f.nor.next_edge(f.ctx.now), Some(at), "the suspend's taking effect");
    f.tick(20);
    assert_eq!(
        f.nor.next_edge(f.ctx.now),
        None,
        "suspended: only a command moves the die"
    );
    f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR); // resume
    let left = f.nor.busy_until;
    assert_eq!(f.nor.next_edge(f.ctx.now), Some(left), "resumed: the erase's new end");
    f.tick(left - f.ctx.now);
    assert_eq!(f.amd_poll(MAIN_SECTOR, 0xFFFF), 0, "the read at the edge retires it");
    assert_eq!(f.nor.next_edge(f.ctx.now), None);
}

/// A word programmed into another sector while an erase is suspended: the die answers the program's status, then is back
/// in the suspended erase, which goes on by its command with the rest of its time (Samsung K8S6415ET(B)B, Rev 1.1, p.16
/// and table 10). A die without the fact takes the program in the erase's place.
#[test]
fn a_word_programmed_in_a_suspended_erase_leaves_the_erase_waiting() {
    let mut f = Fx::new("nor-suspend-program", Cmdset::Amd, MFR_SAMSUNG, 0x22FA, 0);
    let mut g = Fx::new("nor-suspend-program-b", Cmdset::Amd, MFR_SAMSUNG, 0x22FA, 0);
    for d in [&mut f, &mut g] {
        d.nor.cfg.suspended_program = true;
        d.nor.cfg.t_program = 50;
        d.nor.cfg.t_erase = 1000;
        d.nor.cfg.t_suspend = 20;
    }
    let bank = f.nor.cfg.geom.bank_bytes;
    let (near, far) = (MAIN_SECTOR ^ 0x1_0000, MAIN_SECTOR ^ bank);
    assert_eq!(near / bank, MAIN_SECTOR / bank, "another sector of the erase's bank");
    f.amd_erase(MAIN_SECTOR);
    f.tick(100);
    f.wr(MAIN_SECTOR, AMD_SUSPEND);
    f.tick(20); // 880 owed
    for (k, at) in [near + 0x40, far + 0x40].into_iter().enumerate() {
        f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
        f.wr(at, 0x1234);
        let (s0, s1) = (f.rd(at), f.rd(at));
        assert_eq!(
            s0 & (DQ7 | DQ5 | DQ3),
            DQ7,
            "the word's DQ7 complemented, no DQ5, no DQ3"
        );
        assert_eq!(s0 ^ s1, DQ6, "DQ6 toggles");
        assert_eq!(f.nor.next_edge(f.ctx.now), Some(f.ctx.now + 50), "the program's end");
        assert!(!f.nor.reads_array(MAIN_SECTOR, f.ctx.now), "the suspended sector");
        if k == 1 {
            // the program works in another bank than the suspended sector's
            assert_eq!(f.rd(MAIN_SECTOR) & DQ7, DQ7, "it answers as suspended");
            assert_eq!(f.rd(near + 0x40), 0x1234, "its bank's other sectors answer the array");
        }
        // saved with the word half programmed
        f.tick(25);
        g.ctx.now = f.ctx.now;
        state_roundtrip(&mut f, &mut g);
        f.tick(25);
        assert_eq!(f.rd(at), 0x1234, "the array again, with no command");
        assert!(f.nor.op == op::ERASE && f.nor.suspended, "back in the suspended erase");
        assert_eq!(f.nor.erase_left, 880, "what it was owed");
        let (s0, s1) = (f.rd(MAIN_SECTOR), f.rd(MAIN_SECTOR));
        assert_eq!((s0 & DQ7, s0 ^ s1), (DQ7, DQ2), "the suspended sector's status");
        assert_eq!(f.nor.next_edge(f.ctx.now), None, "only a command moves the die");
    }
    // the copy taken in the middle of the second word goes the same way
    g.tick(25);
    assert_eq!(g.rd(far + 0x40), 0x1234);
    for d in [&mut f, &mut g] {
        d.wr(MAIN_SECTOR, AMD_ERASE_SECTOR); // resume
        assert_eq!(d.nor.n_resume, 1);
        d.tick(879);
        assert_eq!(d.amd_poll(MAIN_SECTOR, 0xFFFF), 0xFF);
        d.tick(1);
        assert_eq!(d.amd_poll(MAIN_SECTOR, 0xFFFF), 0);
        assert_eq!(d.nor.op, op::NONE);
        assert_eq!(d.rd(MAIN_SECTOR), 0xFFFF);
    }
    // without the fact the program ends the erase, and the resume is no command
    f.nor.cfg.suspended_program = false;
    f.amd_erase(MAIN_SECTOR);
    f.tick(100);
    f.wr(MAIN_SECTOR, AMD_SUSPEND);
    f.tick(20);
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    f.wr(near + 0x42, 0x4321);
    f.tick(50);
    assert_eq!(f.rd(near + 0x42), 0x4321);
    assert_eq!(f.nor.op, op::NONE);
    let ignored = f.nor.n_ignored_cmd;
    f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR);
    assert_eq!(f.nor.n_ignored_cmd, ignored + 1);
}

/// A reset of the die ends what it was doing and leaves every bank in read mode (Samsung K8S6415ET(B)B, Rev 1.1, p.14):
/// with an erase at work, with one suspended, and with one that waits behind a word being programmed. Nothing of the
/// erase is left to resume, and a new one takes its whole time. The part promises nothing of a cut sector's cells; here
/// they read erased.
#[test]
fn a_reset_leaves_no_erase_at_work_or_waiting() {
    for stage in ["at work", "suspended", "behind a word"] {
        let mut f = Fx::new("nor-reset-erase", Cmdset::Amd, MFR_SAMSUNG, 0x22FA, 0);
        f.nor.cfg.suspended_program = true;
        f.nor.cfg.t_program = 50;
        f.nor.cfg.t_erase = 1000;
        f.nor.cfg.t_suspend = 20;
        let bank = f.nor.cfg.geom.bank_bytes;
        let banks = f.nor.cfg.geom.total_bytes / bank;
        let near = MAIN_SECTOR ^ 0x1_0000;
        for b in 0..banks {
            let at = (b * bank + near % bank) as usize;
            f.die_mut()[at..at + 2].copy_from_slice(&0x5AA5u16.to_be_bytes());
        }
        f.amd_erase(MAIN_SECTOR);
        f.tick(100);
        if stage != "at work" {
            f.wr(MAIN_SECTOR, AMD_SUSPEND);
            f.tick(20);
        }
        if stage == "behind a word" {
            f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
            f.wr(near + 0x40, 0x1234);
            f.tick(25);
            assert!(f.nor.op == op::PROGRAM && f.nor.suspended, "the erase waits");
        }
        f.nor.reset();
        assert_eq!(
            (f.nor.op, f.nor.suspended, f.nor.erase_left),
            (op::NONE, false, 0),
            "{stage}"
        );
        assert_eq!(f.nor.next_edge(f.ctx.now), None, "{stage}: nothing due");
        for b in 0..banks {
            let at = b * bank + near % bank;
            assert!(f.nor.reads_array(at, f.ctx.now), "{stage}: 0x{at:X}");
            assert_eq!(f.rd(at), 0x5AA5, "{stage}: 0x{at:X}");
        }
        assert_eq!(f.rd(MAIN_SECTOR), 0xFFFF, "{stage}: the cut sector answers its cells");
        let ignored = f.nor.n_ignored_cmd;
        f.wr(MAIN_SECTOR, AMD_ERASE_SECTOR);
        assert_eq!(f.nor.n_ignored_cmd, ignored + 1, "{stage}: nothing to resume");
        f.tick(2000);
        f.amd_erase(MAIN_SECTOR);
        f.tick(999);
        assert_eq!(f.amd_poll(MAIN_SECTOR, 0xFFFF), 0xFF, "{stage}: a new erase, whole");
        f.tick(1);
        assert_eq!(f.amd_poll(MAIN_SECTOR, 0xFFFF), 0, "{stage}");
        assert_eq!(f.nor.op, op::NONE, "{stage}");
    }
}

/// A die without [`NorConfig::suspended_program`], as every family's but WD2's is: an erase, a suspend, a word programmed
/// into another sector then, and the resume, which finds no erase; after it an erase suspended and resumed with nothing
/// between. Each answer and each edge is written down here, for both command sets, on a part with banks and on one
/// without.
#[test]
fn a_die_without_the_suspended_program_keeps_its_answers() {
    /// What the erased sector, a word of its neighbour and a word of another bank answer, read in this order, and the
    /// die's next edge.
    type Look = ([u16; 3], Option<u64>);
    /// The neighbour's word before the program and after it, and the other bank's.
    const WORDS: [u16; 3] = [0x5A5A, 0x1210, 0x3C3C];
    const AFTER: Look = ([0xFFFF, WORDS[1], WORDS[2]], None);
    let amd_banks: &[Look] = &[
        ([0x0008, 0x0048, WORDS[2]], Some(1000)), // erasing
        ([0x000C, 0x0048, WORDS[2]], Some(120)),  // the suspend's latency
        ([0x0080, WORDS[0], WORDS[2]], None),     // suspended
        ([0x0080, 0x00C0, WORDS[2]], Some(170)),  // the program, in the erase's place
        AFTER,                                    // its end
        AFTER,                                    // the resume: no command
        AFTER,                                    // the time the erase was owed, and more
        ([0x000C, 0x0048, WORDS[2]], Some(2170)), // the second erase, resumed
        ([0x0008, 0x0048, WORDS[2]], Some(2170)), // a tick before its end
        AFTER,
    ];
    let amd_one: &[Look] = &[
        ([0x0008, 0x0048, 0x0008], Some(1000)),
        ([0x004C, 0x0008, 0x0048], Some(120)),
        ([0x0080, WORDS[0], WORDS[2]], None),
        ([0x0080, 0x00C0, 0x0080], Some(170)),
        AFTER,
        AFTER,
        AFTER,
        ([0x004C, 0x0008, 0x0048], Some(2170)),
        ([0x0008, 0x0048, 0x0008], Some(2170)),
        AFTER,
    ];
    // the Intel set answers its status until the array is asked for again
    let intel_banks: &[Look] = &[
        ([0x0000, 0x0000, WORDS[2]], Some(1000)),
        ([0x0000, 0x0000, WORDS[2]], Some(120)),
        ([0x00C0, 0x00C0, WORDS[2]], None),
        ([0x00C0, WORDS[0], WORDS[2]], None), // the array asked for
        ([0x0040, 0x0040, WORDS[2]], Some(170)),
        ([0x0080, 0x0080, WORDS[2]], None),
        AFTER, // the array asked for
        AFTER,
        AFTER,
        ([0x0000, 0x0000, WORDS[2]], Some(2170)),
        ([0x0000, 0x0000, WORDS[2]], Some(2170)),
        ([0x0080, 0x0080, WORDS[2]], None),
        AFTER, // the array asked for
    ];
    let intel_one: &[Look] = &[
        ([0x0000; 3], Some(1000)),
        ([0x0000; 3], Some(120)),
        ([0x00C0; 3], None),
        ([0x00C0, WORDS[0], WORDS[2]], None),
        ([0x0040; 3], Some(170)),
        ([0x0080; 3], None),
        AFTER,
        AFTER,
        AFTER,
        ([0x0000; 3], Some(2170)),
        ([0x0000; 3], Some(2170)),
        ([0x0080; 3], None),
        AFTER,
    ];
    for (name, set, banks, want) in [
        ("nor-amd-banks", Cmdset::Amd, true, amd_banks),
        ("nor-amd-one-bank", Cmdset::Amd, false, amd_one),
        ("nor-intel-banks", Cmdset::Intel, true, intel_banks),
        ("nor-intel-one-bank", Cmdset::Intel, false, intel_one),
    ] {
        let mut f = Fx::new(name, set, MFR_SAMSUNG, 0x22FA, 0);
        let (near, far) = (
            (MAIN_SECTOR ^ 0x1_0000) + 0x40,
            (MAIN_SECTOR ^ f.nor.cfg.geom.bank_bytes) + 0x40,
        );
        if !banks {
            f.nor.cfg.geom.bank_bytes = 0;
        }
        f.nor.cfg.t_program = 50;
        f.nor.cfg.t_erase = 1000;
        f.nor.cfg.t_suspend = 20;
        for (at, w) in [(near, WORDS[0]), (far, WORDS[2])] {
            f.die_mut()[at as usize..at as usize + 2].copy_from_slice(&w.to_be_bytes());
        }
        let t0 = f.ctx.now;
        let mut seen: Vec<Look> = Vec::new();
        let look = |f: &mut Fx, seen: &mut Vec<Look>| {
            let words = [MAIN_SECTOR, near, far].map(|at| f.rd(at));
            seen.push((words, f.nor.next_edge(f.ctx.now).map(|t| t - t0)));
        };
        // the array asked for again, which only the Intel set needs
        let array = |f: &mut Fx, seen: &mut Vec<Look>| {
            if set == Cmdset::Intel {
                f.wr(near, INTEL_READ_ARRAY);
                look(f, seen);
            }
        };
        let erase = |f: &mut Fx| {
            if set == Cmdset::Amd {
                f.amd_erase(MAIN_SECTOR);
            } else {
                f.wr(MAIN_SECTOR, INTEL_ERASE_SETUP);
                f.wr(MAIN_SECTOR, INTEL_CONFIRM);
            }
        };
        let (suspend, resume) = if set == Cmdset::Amd {
            (AMD_SUSPEND, AMD_ERASE_SECTOR)
        } else {
            (INTEL_SUSPEND, INTEL_CONFIRM)
        };
        erase(&mut f);
        look(&mut f, &mut seen);
        f.tick(100);
        f.wr(MAIN_SECTOR, suspend);
        look(&mut f, &mut seen);
        f.tick(20);
        look(&mut f, &mut seen);
        array(&mut f, &mut seen);
        if set == Cmdset::Amd {
            f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
        } else {
            f.wr(near, INTEL_PROGRAM1);
        }
        f.wr(near, 0x1234);
        look(&mut f, &mut seen);
        f.tick(50);
        look(&mut f, &mut seen);
        array(&mut f, &mut seen);
        f.wr(MAIN_SECTOR, resume);
        look(&mut f, &mut seen);
        f.tick(1000);
        look(&mut f, &mut seen);
        erase(&mut f);
        f.tick(100);
        f.wr(MAIN_SECTOR, suspend);
        f.tick(20);
        f.wr(MAIN_SECTOR, resume);
        look(&mut f, &mut seen);
        f.tick(879);
        look(&mut f, &mut seen);
        f.tick(1);
        look(&mut f, &mut seen);
        array(&mut f, &mut seen);
        assert_eq!(seen, want, "{name}");
        let n = &f.nor;
        assert_eq!(
            (n.n_erase, n.n_program, n.n_suspend, n.n_resume, n.n_ignored_cmd),
            (2, 1, 2, 1, 1),
            "{name}: its commands, the first resume not one of them"
        );
        assert_eq!((n.t_busy_erase, n.t_busy_program), (2000, 50), "{name}: its busy times");
    }
}

/// A die restored half-way through an erase finishes it at the same tick, and holds what the original holds.
#[test]
fn test_nor_state_roundtrip() {
    let mut a = Fx::new("nor-state-a", Cmdset::Amd, MFR_SAMSUNG, 0x22F0, 0x00E4);
    let mut b = Fx::new("nor-state-b", Cmdset::Amd, MFR_SAMSUNG, 0x22F0, 0x00E4);
    for f in [&mut a, &mut b] {
        f.nor.cfg.t_program = 10;
        f.nor.cfg.t_erase = 5000;
        f.nor.cfg.t_erase_small = 2000;
    }
    for k in 0..8u16 {
        a.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
        a.wr(0x0012_3400 + 2 * u32::from(k), 0x1111 * k);
        a.tick(10);
    }
    a.amd_erase(MAIN_SECTOR);
    a.tick(1700); // a third of the way
    assert_eq!(a.amd_poll(MAIN_SECTOR, 0xFFFF), 0xFF);
    b.ctx.now = a.ctx.now;
    state_roundtrip(&mut a, &mut b);
    assert!(a.die() == b.die());
    let (mut pa, mut pb) = (0u32, 0u32);
    while a.amd_poll(MAIN_SECTOR, 0xFFFF) == 0xFF && pa < 10_000 {
        pa += 1;
        a.tick(1);
    }
    while b.amd_poll(MAIN_SECTOR, 0xFFFF) == 0xFF && pb < 10_000 {
        pb += 1;
        b.tick(1);
    }
    assert_eq!(pb, pa);
    assert_eq!(b.nor.t_busy_erase, a.nor.t_busy_erase);
    assert!(a.die() == b.die());
    assert_eq!(b.rd(0x0012_3402), 0x1111);
}

/// The dirty map: every write to the array marks its chunks, and the set covers every chunk that differs from the
/// die as laid.
#[test]
fn test_nor_dirty_map() {
    let mut a = Fx::new("nor-dirty-a", Cmdset::Amd, MFR_SAMSUNG, 0x22F0, 0x00E4);
    let mut b = Fx::new("nor-dirty-b", Cmdset::Amd, MFR_SAMSUNG, 0x22F0, 0x00E4);
    assert!(a.nor.dirty_ok());
    assert_eq!(a.dirty_chunks(), 0, "as laid");
    // A word programmed marks its one chunk; a 64 KiB erase its sixteen.
    a.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    a.wr(0x0012_3402, 0x1111);
    assert_eq!(a.dirty_chunks(), 1);
    assert!(a.stores.dirty(a.store).unwrap().is_dirty(0x123));
    a.amd_erase(MAIN_SECTOR);
    assert_eq!(a.dirty_chunks(), 1 + 16);
    assert_eq!(a.nor.dirty_misses(&a.stores, None, 0), 0);
    // A byte laid behind the model's back is a miss, until it is declared.
    a.die_mut()[0x0040_0000] = 0x00;
    assert_eq!(a.nor.dirty_misses(&a.stores, None, 0), 1);
    a.nor.mark_written(&mut a.stores, 0x0040_0000, 1);
    assert_eq!(a.nor.dirty_misses(&a.stores, None, 0), 0);
    // A restore marks exactly the chunks it restored: the programmed one and the laid byte's.
    b.ctx.now = a.ctx.now;
    state_roundtrip(&mut a, &mut b);
    assert!(a.die() == b.die());
    assert_eq!(b.dirty_chunks(), 2);
    assert_eq!(b.nor.dirty_misses(&b.stores, None, 0), 0);
}

/// The die's reads key (`Nor::reads_key`) moves with what another master's read of the die answers, and with nothing
/// else: unlock cycles, a reset in read array, the identifier's reads and a status read while the part works leave it;
/// a command that leaves read array, a program's word, an operation's end and a buffered program's words move it.
#[test]
fn the_reads_key_moves_with_what_another_master_reads() {
    let mut f = Fx::new("nor.key", Cmdset::Amd, MFR_SAMSUNG, 0x22F8, 0x701D);
    f.nor.cfg.t_program = 50;
    let k0 = f.nor.reads_key();
    f.wr(CMD_OFF + 0x0AAA, AMD_UNLOCK1);
    f.wr(CMD_OFF + 0x0554, AMD_UNLOCK2);
    assert_eq!(f.nor.reads_key(), k0, "unlock cycles");
    f.wr(CMD_OFF, AMD_RESET);
    assert_eq!(f.nor.reads_key(), k0, "a reset in read array");
    assert_eq!(f.rd(MAIN_SECTOR), 0xFFFF);
    assert_eq!(f.nor.reads_key(), k0, "an array read");
    f.amd_unlock(CMD_OFF, AMD_AUTOSELECT, CMD_OFF + 0x0AAA);
    let id = f.nor.reads_key();
    assert_ne!(id, k0, "autoselect leaves read array");
    assert_eq!(f.rd(CMD_OFF), 0x00EC);
    assert_eq!(f.nor.reads_key(), id, "an identifier's read");
    f.wr(CMD_OFF, AMD_RESET);
    assert_eq!(f.nor.reads_key(), k0, "read array again");
    f.amd_unlock(CMD_OFF, AMD_PROGRAM, CMD_OFF + 0x0AAA);
    assert_eq!(f.nor.reads_key(), k0, "a program's command, before its word");
    f.wr(MAIN_SECTOR + 0x40, 0x1234);
    let busy = f.nor.reads_key();
    assert_ne!(busy, k0, "a program's word");
    let _ = f.rd(MAIN_SECTOR + 0x40);
    assert_eq!(f.nor.reads_key(), busy, "a status read while the part works");
    f.tick(50);
    let _ = f.rd(MAIN_SECTOR + 0x40);
    assert_ne!(f.nor.reads_key(), busy, "the program's end");

    let mut g = Fx::new("nor.key-intel", Cmdset::Intel, MFR_INTEL, 0x8876, 0x0002);
    g.wr(MAIN_SECTOR + 0x100, INTEL_WRITE_BUFFER);
    g.wr(MAIN_SECTOR + 0x100, 0x0001); // 2 words: N - 1
    let count = g.nor.reads_key();
    g.wr(MAIN_SECTOR + 0x100, 0x1111);
    assert_ne!(
        g.nor.reads_key(),
        count,
        "a buffered program's word goes into the array at once"
    );
}
