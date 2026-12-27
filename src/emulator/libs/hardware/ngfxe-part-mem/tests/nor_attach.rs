// SPDX-License-Identifier: MPL-2.0

//! The NOR on the bus, through the bus's reads and writes rather than the device surface.
//!
//! The accept tables ([`ACCEPT_0408`], [`ACCEPT_0634`]) are the two builds' JEDEC triples in the order the firmware
//! walks them: part identities, not firmware bytes. The fetch path is checked on the view, as these tests run no core.

#![allow(clippy::disallowed_macros, clippy::print_stderr)]

#[path = "support/parts.rs"]
mod parts;

use ngfxe_emu_bus::{
    Backing, Bus, DevId, Device, DeviceSet, NoObserver, Region, SpaceState, Stores, View, kind, widths,
};
use ngfxe_emu_core::{Access, AccessCtx, Ctx, Effects, FaultPolicy, NetId, ResetKind, Time, ViewId, Width};
use ngfxe_emu_state::Registry;
use ngfxe_emu_state::Visit;
use ngfxe_part_mem::nor::cmd::*;
use ngfxe_part_mem::nor::die::{mode, op};
use ngfxe_part_mem::nor::state::die_of;
use ngfxe_part_mem::nor::{
    CellOrder, Cmdset, NEVER, NorAttach, NorAttachConfig, NorConfig, NorDev, NorError, NorFetch, NorJedec, NorSection,
    cmdset_for_mfr,
};
use parts::{MASTER_PER_TICK, geom_128m_top_boot};

const DIE_BYTES: usize = 0x100_0000;
const FLASH_BASE: u32 = 0x0100_0000;
const ALIAS_BASE: u32 = 0x0900_0000;
/// Where the firmware talks to the flash: die offset 0x00A00000 through either window (bank table 0x016BACE4) \[C\].
const CMD_OFF: u32 = 0x00A0_0000;
const MAIN_SECTOR: u32 = 0x00FE_0000;
/// Fixture durations, not measurements: a test that observes a busy window asks for one.
const T_PROGRAM: u64 = 4;
const T_ERASE: u64 = 8;
/// The exception vector page: mGBA's reset fetches at 0 (the real map has PDRAM there).
const VEC_BASE: u32 = 0x0000_0000;
const VEC_BYTES: u32 = 0x0001_0000;
const NOR_DEV: DevId = DevId(0);

/// A tiny image: `b .` in big-endian ARM, then a marker; every byte past it reads 0xFF.
const K_IMAGE: [u8; 12] = [
    0xEA, 0xFF, 0xFF, 0xFE, // 0x00: b .
    0xDE, 0xAD, 0xBE, 0xEF, // 0x04
    0x12, 0x34, 0x56, 0x78, // 0x08
];

#[derive(Clone, Copy, Debug)]
struct Row {
    mfr: u16,
    dev: u16,
    ext: u16,
}

/// The first AMD-set row of 06.34's table whose ext is not the wildcard (its first row, [`ACCEPT_0634`]).
const AMD_ROW: Row = Row {
    mfr: 0x0001,
    dev: 0x007E,
    ext: 0x7111,
};
/// The first Intel-set, non-ST row of 04.08's table whose ext is not the wildcard (its sixth row).
const INTEL_ROW: Row = Row {
    mfr: 0x0089,
    dev: 0x8874,
    ext: 0x0002,
};

/// The node's devices: the attach at [`NOR_DEV`].
struct Devs {
    nor: NorAttach,
}

fn nor_of(d: &mut Devs) -> &mut NorAttach {
    &mut d.nor
}

impl DeviceSet for Devs {
    fn read(&mut self, dev: DevId, a: &Access, stores: &mut Stores, fx: &mut Effects) -> u32 {
        match dev {
            NOR_DEV => NorDev {
                att: &mut self.nor,
                stores,
            }
            .read(a, fx),
            _ => 0,
        }
    }
    fn write(&mut self, dev: DevId, a: &Access, v: u32, stores: &mut Stores, fx: &mut Effects) {
        if dev == NOR_DEV {
            NorDev {
                att: &mut self.nor,
                stores,
            }
            .write(a, v, fx);
        }
    }
    fn raise(&mut self, _: NetId) {}
    fn lower(&mut self, _: NetId) {}
}

/// The attach's configuration for `row`'s die, built in a frame of its own (the fixture's frame stays under clippy's
/// limit).
fn attach_config(row: &Row, with_alias: bool, burst_at_reset: bool) -> NorAttachConfig {
    NorAttachConfig {
        nor: NorConfig {
            name: "nor",
            geom: geom_128m_top_boot(),
            cmdset: Cmdset::Amd,
            jedec: NorJedec {
                mfr: row.mfr,
                dev: row.dev,
                ext: row.ext,
            },
            device_words: None,
            rcr_reset: 0x8000, // [S]
            t_program: T_PROGRAM,
            t_erase: T_ERASE,
            t_erase_small: 0,
            t_suspend: 0,
            suspended_program: false,
            master_per_tick: MASTER_PER_TICK,
            order: CellOrder::Be,
        },
        base: FLASH_BASE,
        size: DIE_BYTES as u32,
        alias_base: if with_alias { ALIAS_BASE } else { 0 },
        exec_ok: true,
        widths: widths::ALL,
        burst_at_reset,
        image_bytes: K_IMAGE.len(),
        // Distinct non-zero wait states show which table is installed; they claim nothing.
        ws_async: [[3, 4], [5, 6]],
        ws_burst: [[1, 1], [2, 2]],
        ..NorAttachConfig::default()
    }
}

/// The fixture: a view, the stores, the context, the attach.
struct Fx {
    views: [View; 1],
    stores: Stores,
    ctx: Ctx,
    devs: Devs,
    obs: NoObserver,
    die: ngfxe_emu_core::StoreId,
}

impl Fx {
    fn new(row: &Row, with_alias: bool, burst_at_reset: bool) -> Result<Fx, NorError> {
        let mut views = [View::new(ViewId(0))];
        let mut stores = Stores::new();
        let mut ctx = Ctx::new("nor-attach");
        let vec = stores.add_zeroed("vectors", VEC_BYTES as usize);
        let r = Region {
            exec_ok: true,
            backing: Some(Backing { store: vec, offset: 0 }),
            ..Region::new("vectors", VEC_BASE, VEC_BYTES, kind::RAM)
        };
        views[0].add(r, &stores).unwrap();
        // ZERO, not ABORT: an ID or CFI address the model does not carry is reported, not a stop.
        ctx.fx.set_fault_policy(FaultPolicy::Zero);
        let die = stores.add_zeroed("die", DIE_BYTES);
        let image = Some(K_IMAGE.to_vec().into_boxed_slice());
        let nor = NorAttach::new(
            attach_config(row, with_alias, burst_at_reset),
            image,
            &mut stores,
            die,
            NOR_DEV,
        )?;
        let mut f = Fx {
            views,
            stores,
            ctx,
            devs: Devs { nor },
            obs: NoObserver,
            die,
        };
        NorAttach::attach(&mut f.bus(), nor_of)?;
        Ok(f)
    }

    fn bus(&mut self) -> Bus<'_, Devs, NoObserver> {
        Bus {
            views: &mut self.views,
            view: 0,
            stores: &mut self.stores,
            devs: &mut self.devs,
            ctx: &mut self.ctx,
            obs: &mut self.obs,
        }
    }

    fn att(&self) -> &NorAttach {
        &self.devs.nor
    }

    fn ac(&self) -> AccessCtx {
        AccessCtx::harness(Time(self.ctx.now * MASTER_PER_TICK))
    }

    fn wr(&mut self, addr: u32, v: u16) {
        let ac = self.ac();
        self.bus().write16(&ac, addr, v);
    }

    fn rd(&mut self, addr: u32) -> u16 {
        let ac = self.ac();
        self.bus().read16(&ac, addr)
    }

    fn rd32(&mut self, addr: u32) -> u32 {
        let ac = self.ac();
        self.bus().read32(&ac, addr)
    }

    fn rd8(&mut self, addr: u32) -> u8 {
        let ac = self.ac();
        self.bus().read8(&ac, addr)
    }

    /// A direct device write: the bracket outside the address map.
    fn dev_write(&mut self, off: u32, v: u16) {
        let ac = self.ac();
        self.bus().device_write(NOR_DEV, &ac, off, Width::W16, u32::from(v));
    }

    /// The device's own peek entry (counted: `n_peek`).
    fn dev_peek(&mut self, off: u32) -> u32 {
        NorDev {
            att: &mut self.devs.nor,
            stores: &mut self.stores,
        }
        .peek_counted(off, Width::W16)
        .unwrap()
    }

    /// A reset of the attach, then its holder drains what it queued.
    fn reset(&mut self, kind: ResetKind) {
        NorDev {
            att: &mut self.devs.nor,
            stores: &mut self.stores,
        }
        .reset(kind, &mut self.ctx);
        self.bus().drain();
    }

    fn tick(&mut self, d: u64) {
        self.ctx.now += d;
    }

    fn region(&self, base: u32) -> &Region {
        let v = &self.views[0];
        v.region(v.region_at(base).unwrap()).unwrap()
    }

    fn region_mut(&mut self, base: u32) -> &mut Region {
        let i = self.views[0].region_at(base).unwrap();
        self.views[0].region_mut(i).unwrap()
    }

    fn amd_unlock(&mut self, base: u32) {
        self.wr(base + 0x0AAA, AMD_UNLOCK1);
        self.wr(base + 0x0554, AMD_UNLOCK2);
    }
}

/// The regions' shape: the window and its alias, both over the die.
fn region_shape(f: &mut Fx) {
    let (r, a) = (*f.region(FLASH_BASE), *f.region(ALIAS_BASE));
    assert_eq!(r.base, FLASH_BASE);
    assert_eq!(r.size, DIE_BYTES as u32);
    assert_eq!(
        r.backing,
        Some(Backing {
            store: f.die,
            offset: 0
        })
    );
    assert_eq!(r.dev, Some(NOR_DEV));
    assert!(r.exec_ok);
    assert!(!r.writable, "a write reaching the backing would be a routing bug");
    // The alias is a real region over the same die, not an alias_delta window.
    assert_eq!(a.base, ALIAS_BASE);
    assert_eq!(a.alias_delta, 0);
    assert_eq!(a.backing, r.backing);
    assert_eq!(a.dev, r.dev);
    assert_eq!(r.size & (r.size - 1), 0);
    assert_eq!(r.base & (r.size - 1), 0);
    assert_eq!(a.base & (a.size - 1), 0);
    // The measurement cost exactly one write, and it left nothing behind.
    assert_eq!(f.att().n_probe_writes, 1);
    assert_eq!(f.att().n_write, 0);
    assert_eq!(f.att().nor.n_reset, 0);
    assert_eq!(f.rd(FLASH_BASE), 0xEAFF, "image byte 0 intact");
    // The probe's write is the view's first, and counted; the reset left the fast path live.
    assert!(f.att().fast_reads, "the bus dispatches FLASH-kind writes to the device");
}

/// The write-dispatch invariant: a write through the bus in FLASH kind reaches the device iff `fast_reads`; a read in
/// FLASH kind never enters the model.
fn write_dispatch_invariant(f: &mut Fx) {
    let (kind0, wr0) = (f.region(FLASH_BASE).kind, f.region(FLASH_BASE).writable);
    let n0 = f.att().n_write;
    let save = [f.stores.bytes(f.die)[0], f.stores.bytes(f.die)[1]];
    f.region_mut(FLASH_BASE).kind = kind::FLASH;
    f.region_mut(FLASH_BASE).writable = true;
    f.wr(FLASH_BASE, INTEL_READ_ARRAY);
    let saw = f.att().n_write != n0;
    assert_eq!(
        saw,
        f.att().fast_reads,
        "attach's measured write dispatch disagrees with the bus"
    );
    let nr0 = f.att().n_read;
    let _ = f.rd(FLASH_BASE + 8);
    assert_eq!(f.att().n_read, nr0);
    f.region_mut(FLASH_BASE).kind = kind0;
    f.region_mut(FLASH_BASE).writable = wr0;
    f.stores.bytes_mut(f.die)[..2].copy_from_slice(&save);
    f.reset(ResetKind::PowerOn);
}

/// The fast path, simulated: the kind flips, with command cycles delivered to the device directly.
fn fast_path_simulated(f: &mut Fx) {
    let measured = f.att().fast_reads;
    f.devs.nor.fast_reads = true;
    f.reset(ResetKind::PowerOn);
    assert_eq!(f.region(FLASH_BASE).kind, kind::FLASH);
    assert_eq!(f.region(ALIAS_BASE).kind, kind::FLASH);
    let flips0 = f.att().n_kind_flips;
    // An array read now costs nothing: it never enters the model.
    let (nr0, arr0) = (f.att().n_read, f.att().n_array_reads_via_device);
    assert_eq!(f.rd(FLASH_BASE + 8), 0x1234);
    assert_eq!(f.rd32(FLASH_BASE + 4), 0xDEAD_BEEF);
    assert_eq!(f.rd(ALIAS_BASE + 8), 0x1234);
    assert_eq!(f.att().n_read, nr0);
    assert_eq!(f.att().n_array_reads_via_device, arr0);
    // Autoselect: both windows move to MMIO before the next read.
    f.dev_write(0x0AAA, AMD_UNLOCK1);
    f.dev_write(0x0554, AMD_UNLOCK2);
    f.dev_write(0x0AAA, AMD_AUTOSELECT);
    assert_eq!(f.att().nor.mode, mode::ID);
    assert_eq!(f.region(FLASH_BASE).kind, kind::MMIO);
    assert_eq!(f.region(ALIAS_BASE).kind, kind::MMIO);
    assert!(f.att().n_kind_flips > flips0);
    // ... and the identifier comes back through the ordinary bus read.
    let jedec = f.att().nor.cfg.jedec;
    assert_eq!(f.rd(FLASH_BASE), jedec.mfr);
    assert_eq!(f.rd(ALIAS_BASE + 2), jedec.dev);
    assert!(f.att().n_read > nr0);
    // Reset returns the die to the array, and the fast path with it.
    f.dev_write(0, AMD_RESET);
    assert_eq!(f.region(FLASH_BASE).kind, kind::FLASH);
    let nr1 = f.att().n_read;
    assert_eq!(f.rd(FLASH_BASE + 8), 0x1234);
    assert_eq!(f.att().n_read, nr1);
    // A live embedded algorithm is not transparent, though the AMD mode stays ARRAY.
    f.dev_write(0x0AAA, AMD_UNLOCK1);
    f.dev_write(0x0554, AMD_UNLOCK2);
    f.dev_write(0x0AAA, AMD_PROGRAM);
    f.dev_write(MAIN_SECTOR, 0x0F0F);
    assert_eq!(f.att().nor.mode, mode::ARRAY);
    assert_eq!(f.att().nor.op, op::PROGRAM);
    assert_eq!(f.region(FLASH_BASE).kind, kind::MMIO);
    f.tick(T_PROGRAM);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR), 0x0F0F);
    assert_eq!(f.region(FLASH_BASE).kind, kind::FLASH, "retired on that read");
    f.devs.nor.fast_reads = measured;
    f.reset(ResetKind::PowerOn);
    assert_eq!(
        f.region(FLASH_BASE).kind,
        if measured { kind::FLASH } else { kind::MMIO }
    );
    // Undo the program so the later sections see an erased sector.
    let store = f.die;
    assert_eq!(f.devs.nor.nor.erase_sector(&mut f.stores, MAIN_SECTOR), Ok(()));
    assert_eq!(f.stores.bytes(store)[MAIN_SECTOR as usize], 0xFF);
}

/// The fetch from the attached flash, on the view: the fetch region is the die's backing whatever the kind, and no
/// fetch reaches the model.
fn fetch_from_attached_flash(f: &mut Fx) {
    let r = *f.region(FLASH_BASE);
    assert!(r.kind == kind::MMIO || r.kind == kind::FLASH);
    let v = &f.views[0];
    let fr = v.fetch_region(FLASH_BASE).expect("the flash is a fetch region");
    assert_eq!(
        v.region(fr).unwrap().backing,
        Some(Backing {
            store: f.die,
            offset: 0
        })
    );
    // mGBA masks the pc with size - 1 into the backing: the image's own `b .` is what executes.
    assert_eq!(r.size - 1, DIE_BYTES as u32 - 1);
    assert_eq!(&f.stores.bytes(f.die)[..4], &[0xEA, 0xFF, 0xFF, 0xFE]);
    let reads0 = f.att().n_read;
    let mut word = [0u8; 4];
    assert!(f.bus().peek(FLASH_BASE, &mut word));
    assert_eq!(word, [0xEA, 0xFF, 0xFF, 0xFE]);
    assert_eq!(f.att().n_read, reads0, "no fetch reached the model");
}

/// Array reads through both windows, the host-side loader and the debugger's path.
fn array_reads(f: &mut Fx) {
    assert_eq!(f.rd(FLASH_BASE), 0xEAFF);
    assert_eq!(f.rd(FLASH_BASE + 8), 0x1234);
    assert_eq!(f.rd32(FLASH_BASE + 4), 0xDEAD_BEEF);
    assert_eq!(f.rd8(FLASH_BASE + 9), 0x34);
    assert_eq!(f.rd(FLASH_BASE + 0x100), 0xFFFF, "an erased cell is ONE");
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR), 0xFFFF);
    assert_eq!(f.rd(ALIAS_BASE + 8), 0x1234, "the alias window is the same die");
    // The host-side loader, and the debugger's side-effect-free path over it.
    let pat = [0xC0u8, 0xDE, 0xF0, 0x0D];
    assert_eq!(f.devs.nor.load(&mut f.stores, 0x200, &pat), Ok(()));
    assert_eq!(f.rd(FLASH_BASE + 0x200), 0xC0DE);
    assert_eq!(f.rd(ALIAS_BASE + 0x202), 0xF00D);
    // The load differs from the die as laid, and the dirty map covers it.
    assert_eq!(f.att().nor.dirty_misses(&f.stores, Some(&K_IMAGE), K_IMAGE.len()), 0);
    let mut peek = [0u8; 4];
    assert!(f.bus().peek(FLASH_BASE + 0x200, &mut peek));
    assert_eq!(peek[0], 0xC0);
    assert_eq!(peek[3], 0x0D);
    // The device's own peek entry: the array, and counted.
    let np0 = f.att().n_peek;
    assert_eq!(f.dev_peek(0x200), 0xC0DE);
    assert_eq!(f.att().n_peek, np0 + 1);
    // Out of range is refused, not truncated.
    assert_eq!(
        f.devs.nor.load(&mut f.stores, DIE_BYTES - 2, &pat),
        Err(NorError::Inval)
    );
}

/// The AMD read-ID: through both windows, and the firmware's own arrangement.
fn amd_read_id(f: &mut Fx, row: &Row) {
    assert_eq!(f.att().nor.cfg.cmdset, Cmdset::Amd);
    f.amd_unlock(FLASH_BASE);
    f.wr(FLASH_BASE + 0x0AAA, AMD_AUTOSELECT);
    assert_eq!(f.att().nor.mode, mode::ID);
    assert_eq!(f.region(FLASH_BASE).kind, kind::MMIO);
    assert_eq!(f.rd(FLASH_BASE), row.mfr);
    assert_eq!(f.rd(FLASH_BASE + 2), row.dev);
    assert_eq!(f.rd(FLASH_BASE + 6), row.ext);
    assert_eq!(f.rd32(FLASH_BASE), (u32::from(row.mfr) << 16) | u32::from(row.dev));
    // The debugger's peek still sees the array and leaves the die in autoselect.
    assert_eq!(f.dev_peek(8), 0x1234);
    assert_eq!(f.att().nor.mode, mode::ID);
    assert_eq!(f.region(FLASH_BASE).kind, kind::MMIO);
    assert_eq!(
        u16::from(f.rd8(FLASH_BASE + 1)),
        row.mfr & 0xFF,
        "a byte takes the lane"
    );
    f.wr(FLASH_BASE, AMD_RESET);
    assert_eq!(f.att().nor.mode, mode::ARRAY);
    assert_eq!(f.rd(FLASH_BASE + 8), 0x1234);
    // The firmware's arrangement: commands at 0x01A00000, answers through the raw alias 0x09A00000.
    f.amd_unlock(FLASH_BASE + CMD_OFF);
    f.wr(FLASH_BASE + CMD_OFF + 0x0AAA, AMD_AUTOSELECT);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF), row.mfr);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF + 2), row.dev);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF + 6), row.ext);
    // The reverse route: a command through the alias reaches the same die.
    f.wr(ALIAS_BASE + CMD_OFF, AMD_RESET);
    assert_eq!(f.att().nor.mode, mode::ARRAY);
    assert_eq!(f.rd(ALIAS_BASE + 8), 0x1234);
    // An AMD-set die does not answer a bare Intel read-identifier (RAM 0x0654) [C].
    f.wr(FLASH_BASE + CMD_OFF, INTEL_READ_ID);
    assert_eq!(f.rd(FLASH_BASE + CMD_OFF), 0xFFFF);
    assert_eq!(f.att().nor.mode, mode::ARRAY);
}

/// AMD program and erase, and the kind flipping the fast path depends on.
fn amd_program_erase(f: &mut Fx) {
    let flips0 = f.att().n_kind_flips;
    let erases0 = f.att().nor.n_erase;
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR), 0xFFFF);
    f.amd_unlock(FLASH_BASE);
    f.wr(FLASH_BASE + 0x0AAA, AMD_PROGRAM);
    f.wr(FLASH_BASE + MAIN_SECTOR, 0x1234);
    assert_eq!(f.att().nor.op, op::PROGRAM);
    assert_eq!(f.region(FLASH_BASE).kind, kind::MMIO);
    let s1 = f.rd(FLASH_BASE + MAIN_SECTOR);
    let s2 = f.rd(FLASH_BASE + MAIN_SECTOR);
    assert_eq!(s1 & DQ7, DQ7, "~0x34 bit 7 = 1");
    assert_eq!((s1 ^ s2) & DQ6, DQ6);
    assert_eq!(s1 & DQ5, 0);
    // What a fetch would meet while the word programs.
    let t = f.ctx.now;
    assert_eq!(f.att().fetch(FLASH_BASE + MAIN_SECTOR, t), NorFetch::Status);
    assert_eq!(f.att().fetch(ALIAS_BASE + MAIN_SECTOR + 2, t), NorFetch::Status);
    assert_eq!(f.att().fetch(FLASH_BASE + 8, t), NorFetch::Array);
    assert_eq!(f.att().fetch(ALIAS_BASE + 8, t), NorFetch::Array);
    assert_eq!(f.att().fetch(VEC_BASE + 0x18, t), NorFetch::Elsewhere);
    assert_eq!(f.rd(FLASH_BASE + 8), 0x1234, "a data read, too");
    f.tick(T_PROGRAM);
    assert_eq!(f.att().fetch(FLASH_BASE + MAIN_SECTOR, f.ctx.now), NorFetch::Array);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR), 0x1234);
    assert_eq!(f.att().nor.op, op::NONE);
    // Programming only clears bits.
    f.amd_unlock(FLASH_BASE);
    f.wr(FLASH_BASE + 0x0AAA, AMD_PROGRAM);
    f.wr(FLASH_BASE + MAIN_SECTOR, 0x00FF);
    f.tick(T_PROGRAM);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR), 0x0034);
    // Sector erase, through the alias window this time.
    f.amd_unlock(ALIAS_BASE);
    f.wr(ALIAS_BASE + 0x0AAA, AMD_ERASE_SETUP);
    f.amd_unlock(ALIAS_BASE);
    f.wr(ALIAS_BASE + MAIN_SECTOR, AMD_ERASE_SECTOR);
    assert_eq!(f.att().nor.op, op::ERASE);
    assert_eq!(f.att().nor.n_erase, erases0 + 1);
    f.tick(T_ERASE);
    assert_eq!(f.rd(ALIAS_BASE + MAIN_SECTOR), 0xFFFF);
    assert_eq!(
        f.rd(FLASH_BASE + 0x00FF_0000),
        0xFFFF,
        "the 8 KiB sectors above are untouched"
    );
    assert_eq!(f.rd(FLASH_BASE + 8), 0x1234, "and so is the image");
    // The die is transparent again: with the write dispatch the kind is back to FLASH.
    if f.att().fast_reads {
        assert_eq!(f.region(FLASH_BASE).kind, kind::FLASH);
        assert!(f.att().n_kind_flips > flips0);
    } else {
        assert_eq!(f.region(FLASH_BASE).kind, kind::MMIO);
        assert_eq!(f.att().n_kind_flips, flips0);
        assert!(f.att().n_array_reads_via_device > 0);
    }
}

/// The AMD burst: asynchronous at reset, synchronous only after the configuration write.
fn burst_amd(f: &mut Fx) {
    let async_ws = [[3u8, 4], [5, 6]];
    let burst_ws = [[1u8, 1], [2, 2]];
    let installs0 = f.att().n_ws_installs;
    assert!(!f.att().nor.burst_configured);
    assert_eq!(f.att().burst_enabled_at_access, NEVER);
    assert_eq!(f.region(FLASH_BASE).ws, async_ws, "async wait states at reset");
    assert_eq!(f.region(ALIAS_BASE).ws, async_ws);
    let _ = f.rd(FLASH_BASE + 8);
    assert_eq!(f.att().n_access_burst_timed, 0);
    assert!(f.att().burst_ordering_ok());
    // The configuration-register script: the unlock pair (0xAA to 0x2AAA, 0x55 to 0x1554 here; the firmware's script
    // writes it at 0x0AAA / 0x0554, the same cycles under the A[10:0] mask), then 0xC0 at 0x2AAA (word 0x1555). The
    // value rides in the address [C].
    f.wr(FLASH_BASE + 0x2AAA, AMD_UNLOCK1);
    f.wr(FLASH_BASE + 0x1554, AMD_UNLOCK2);
    f.wr(FLASH_BASE + 0x2AAA, AMD_SET_CFGREG);
    assert!(f.att().nor.burst_configured);
    assert_eq!(f.att().nor.n_cfgreg_writes, 1);
    assert_eq!(f.att().nor.cfgreg_word, 0x1555);
    assert_eq!(f.att().nor.rcr, 0x1555);
    assert_eq!(f.att().n_burst_enable, 1);
    assert!(f.att().burst_enabled_at_access != NEVER);
    assert_eq!(f.att().burst_enabled_at_tick, f.ctx.now);
    assert!(f.att().n_ws_installs > installs0);
    assert_eq!(
        f.region(FLASH_BASE).ws,
        burst_ws,
        "burst wait states after the cfg write"
    );
    assert_eq!(f.region(ALIAS_BASE).ws, burst_ws);
    let _ = f.rd(FLASH_BASE + 8);
    assert!(f.att().burst_ws_installed);
    assert!(f.att().burst_ordering_ok());
    // A reset returns the die to asynchronous read and reopens the window.
    f.reset(ResetKind::Purx);
    assert!(!f.att().nor.burst_configured);
    assert_eq!(f.att().n_access_burst_timed, 0);
    assert_eq!(f.att().burst_enabled_at_access, NEVER);
    assert_eq!(f.region(FLASH_BASE).ws, async_ws, "async wait states after reset");
}

#[test]
fn test_nor_attach_amd_row() {
    let mut fa = Fx::new(&AMD_ROW, true, false).unwrap();
    eprintln!(
        "  fast_reads={} (measured)  region kind={}",
        fa.att().fast_reads,
        fa.region(FLASH_BASE).kind.0
    );
    region_shape(&mut fa);
    write_dispatch_invariant(&mut fa);
    fast_path_simulated(&mut fa);
    fetch_from_attached_flash(&mut fa);
    array_reads(&mut fa);
    amd_read_id(&mut fa, &AMD_ROW);
    amd_program_erase(&mut fa);
    burst_amd(&mut fa);
}

/// The state round trip: the attached die, a word programmed and an erase half done, saved and loaded with the space
/// into a twin.
#[test]
fn test_nor_attach_state_roundtrip() {
    let mut a = Fx::new(&AMD_ROW, true, false).unwrap();
    let mut b = Fx::new(&AMD_ROW, true, false).unwrap();
    a.amd_unlock(FLASH_BASE);
    a.wr(FLASH_BASE + 0x0AAA, AMD_PROGRAM);
    a.wr(FLASH_BASE + MAIN_SECTOR - 0x1_0000, 0x1234);
    a.tick(T_PROGRAM + 1);
    let _ = a.rd(FLASH_BASE + MAIN_SECTOR - 0x1_0000);
    a.amd_unlock(FLASH_BASE);
    a.wr(FLASH_BASE + 0x0AAA, AMD_ERASE_SETUP);
    a.amd_unlock(FLASH_BASE);
    a.wr(FLASH_BASE + MAIN_SECTOR, AMD_ERASE_SECTOR);
    a.tick(T_ERASE / 2);
    assert_eq!(a.region(FLASH_BASE).kind, kind::MMIO);

    let mut reg = Registry::new();
    reg.register("space", 1).unwrap();
    reg.register("nor", 1).unwrap();
    let saved = reg.save(&mut sections(&mut a)).unwrap();
    reg.load(&mut sections(&mut b), &saved).unwrap();
    let again = reg.save(&mut sections(&mut b)).unwrap();
    assert!(saved == again, "space+nor: the twin saves differently");
    b.ctx.now = a.ctx.now;
    assert_eq!(b.region(FLASH_BASE).kind, kind::MMIO);
    assert_eq!(
        b.att().kinds(),
        (kind::MMIO, kind::MMIO),
        "the attach's own record, re-derived"
    );
    assert!(a.stores.bytes(a.die) == b.stores.bytes(b.die));
    assert_eq!(a.att().nor.dirty_misses(&a.stores, Some(&K_IMAGE), K_IMAGE.len()), 0);
    assert_eq!(b.att().nor.dirty_misses(&b.stores, Some(&K_IMAGE), K_IMAGE.len()), 0);
    a.tick(T_ERASE);
    b.tick(T_ERASE);
    let (va, vb) = (a.rd(FLASH_BASE + MAIN_SECTOR), b.rd(FLASH_BASE + MAIN_SECTOR));
    assert_eq!(vb, va);
    assert_eq!(b.rd(FLASH_BASE + MAIN_SECTOR - 0x1_0000), 0x1234);
    let (va, vb) = (a.rd(FLASH_BASE + 4), b.rd(FLASH_BASE + 4));
    assert_eq!(vb, va, "the image");
    assert!(a.stores.bytes(a.die) == b.stores.bytes(b.die));
    assert_eq!(b.region(FLASH_BASE).kind, a.region(FLASH_BASE).kind);
}

/// A saved section read without a machine (`nor::state::die_of`): the die as it was, and a refusal for another base, for
/// a section cut short anywhere and for a chunk no save writes.
#[test]
fn a_saved_section_gives_the_die_back() {
    let mut f = Fx::new(&AMD_ROW, true, false).unwrap();
    for (at, v) in [(0x2_0000, 0x1234), (0x2_0002, 0x5678), (0x7F_FFFE, 0x9ABC)] {
        f.amd_unlock(FLASH_BASE);
        f.wr(FLASH_BASE + 0x0AAA, AMD_PROGRAM);
        f.wr(FLASH_BASE + at, v);
        f.tick(T_PROGRAM + 1);
        assert_eq!(f.rd(FLASH_BASE + at), v);
    }
    let mut reg = Registry::new();
    reg.register("nor", 1).unwrap();
    let saved = reg
        .save(&mut |_: usize, v: &mut dyn ngfxe_emu_state::Visitor| {
            NorSection {
                att: &mut f.devs.nor,
                stores: &mut f.stores,
            }
            .visit(v);
        })
        .unwrap();
    let range = ngfxe_emu_state::Framing::new(&saved).next().unwrap().unwrap().range;
    let section = &saved[range];
    let die = die_of(section, &K_IMAGE).unwrap();
    assert!(die == f.stores.bytes(f.die), "the die");
    assert_eq!(
        die_of(section, &K_IMAGE[1..]).unwrap_err(),
        "it was not taken on this flash image"
    );
    // the counters after the array are not the die's
    let array = section.len() - 2 * (4 + 4096) - 200;
    for n in (0..array).step_by(7).chain([section.len() - 4096]) {
        assert!(die_of(&section[..n], &K_IMAGE).is_err(), "{n}");
    }
    let mut bad = section.to_vec();
    let at = bad.windows(4).rposition(|w| w == 0x7F_F000u32.to_le_bytes()).unwrap();
    bad[at] = 1;
    assert_eq!(
        die_of(&bad, &K_IMAGE).unwrap_err(),
        "the flash in it has a piece at 0x007FF001"
    );
}

/// Until the next edge and the next command, what a read of the die answers follows from what a loop that polls it goes by
/// ([`ngfxe_part_mem::nor::Nor::poll_key`]), and so does what it goes by after the read: both command sets, reads of two
/// banks among commands, faults and time at random.
#[test]
fn a_poll_s_key_tells_what_a_read_answers() {
    for set in [Cmdset::Amd, Cmdset::Intel] {
        let mut f = Fx::new(&AMD_ROW, true, false).unwrap();
        let cfg = &mut f.devs.nor.nor.cfg;
        (cfg.cmdset, cfg.suspended_program) = (set, true);
        (cfg.t_program, cfg.t_erase, cfg.t_suspend) = (30, 90, 5);
        let mut x = 1u32;
        let mut any = |below: u32| {
            x = x.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            (x >> 16) % below
        };
        let mut told = std::collections::BTreeMap::new();
        let mut again = 0;
        for _ in 0..60_000 {
            let at = FLASH_BASE + [0, 2, 0x1_0000, 0x10_0000, 0x11_0002][any(5) as usize];
            match any(40) {
                n @ 0..2 if set == Cmdset::Amd => {
                    f.amd_unlock(FLASH_BASE);
                    if n == 0 {
                        f.wr(FLASH_BASE + 0x0AAA, AMD_ERASE_SETUP);
                        f.amd_unlock(FLASH_BASE);
                        f.wr(at, AMD_ERASE_SECTOR);
                    } else {
                        f.wr(FLASH_BASE + 0x0AAA, AMD_PROGRAM);
                        f.wr(at, any(0x1_0000) as u16);
                    }
                }
                n @ 0..2 => {
                    f.wr(at, [INTEL_ERASE_SETUP, INTEL_PROGRAM1][n as usize]);
                    f.wr(at, INTEL_CONFIRM);
                }
                2 if set == Cmdset::Amd => f.wr(at, [AMD_SUSPEND, AMD_ERASE_SECTOR, AMD_RESET][any(3) as usize]),
                2 => f.wr(at, [INTEL_SUSPEND, INTEL_CONFIRM][any(2) as usize]),
                3 if set == Cmdset::Intel => {
                    f.wr(
                        at,
                        [INTEL_READ_ARRAY, INTEL_READ_STATUS, INTEL_CLEAR_STATUS][any(3) as usize],
                    );
                }
                4 => f.tick(u64::from(any(40))),
                5 if any(4) == 0 => f.devs.nor.nor.fault = any(3),
                _ => {
                    let edge = f.att().nor.next_edge(f.ctx.now);
                    let Some(key) = f.att().nor.poll_key().filter(|_| edge.is_none_or(|e| f.ctx.now < e)) else {
                        continue;
                    };
                    let answer = (f.rd(at), f.att().nor.poll_key());
                    match told.entry(format!("{at:x} {edge:?} {key:?}")) {
                        std::collections::btree_map::Entry::Occupied(e) => {
                            assert_eq!(e.get(), &answer, "{}", e.key());
                            again += 1;
                        }
                        std::collections::btree_map::Entry::Vacant(e) => {
                            e.insert(answer);
                        }
                    }
                }
            }
        }
        assert!(again > 10_000, "{again} reads told before");
    }
}

/// Reads of a loop that polls the die, counted and not made ([`NorAttach::passed_reads`]), leave what made ones do up to
/// the operation's edge, where the die would answer after them as before ([`ngfxe_part_mem::nor::Nor::poll_key`]): a busy
/// die after two reads, for one moves its toggle bits, one that answers its array after any. One that answers its
/// identifier is left out.
#[test]
fn polls_counted_leave_what_made_ones_do() {
    for (busy, burst) in [(true, false), (true, true), (false, false), (false, true)] {
        let after = |made: bool| {
            let mut f = Fx::new(&AMD_ROW, true, false).unwrap();
            if !busy {
                // every read by the device, the array's too
                f.devs.nor.fast_reads = false;
                f.reset(ResetKind::PowerOn);
            }
            if burst {
                f.wr(FLASH_BASE + 0x2AAA, AMD_UNLOCK1);
                f.wr(FLASH_BASE + 0x1554, AMD_UNLOCK2);
                f.wr(FLASH_BASE + 0x2AAA, AMD_SET_CFGREG);
            }
            if busy {
                f.amd_unlock(FLASH_BASE);
                f.wr(FLASH_BASE + 0x0AAA, AMD_ERASE_SETUP);
                f.amd_unlock(FLASH_BASE);
                f.wr(FLASH_BASE + MAIN_SECTOR, AMD_ERASE_SECTOR);
            }
            let (at, key) = (FLASH_BASE + MAIN_SECTOR, f.att().nor.poll_key());
            assert!(key.is_some());
            let one = f.rd(at);
            assert_eq!(f.att().nor.poll_key() != key, busy);
            let two = f.rd(at);
            assert_eq!((f.att().nor.poll_key(), one != two), (key, busy));
            if made {
                for _ in 0..3 {
                    assert_eq!((f.rd(at), f.rd(at)), (one, two));
                }
            } else {
                f.devs.nor.passed_reads(6);
            }
            assert!(f.att().nor.next_edge(f.ctx.now).is_some() == busy);
            let mut reg = Registry::new();
            reg.register("nor", 1).unwrap();
            let mut s = sections(&mut f);
            let saved = reg.save(&mut |_: usize, v: &mut dyn ngfxe_emu_state::Visitor| s(1, v));
            drop(s);
            let a = f.att();
            (
                saved.unwrap(),
                a.n_read,
                a.n_access_burst_timed,
                a.n_array_reads_via_device,
            )
        };
        let (made, counted) = (after(true), after(false));
        assert!(made == counted, "busy {busy}, burst {burst}");
        // a write is timed too, and setting the erase up takes six
        let timed = if busy { 8 + 6 } else { 8 };
        assert_eq!(
            (made.1, made.2, made.3),
            (8, if burst { timed } else { 0 }, if busy { 0 } else { 8 })
        );
    }
    let mut f = Fx::new(&AMD_ROW, true, false).unwrap();
    f.amd_unlock(FLASH_BASE);
    f.wr(FLASH_BASE + 0x0AAA, AMD_AUTOSELECT);
    assert_eq!(f.att().nor.poll_key(), None);
    // ... nor one with a bank that does
    let mut f = Fx::new(&INTEL_ROW, true, false).unwrap();
    f.wr(FLASH_BASE, INTEL_READ_ID);
    f.wr(FLASH_BASE + 0x10_0000, INTEL_READ_ARRAY);
    assert_eq!((f.att().nor.mode, f.att().nor.poll_key()), (mode::ARRAY, None));
}

/// The machine's two sections over a fixture, in registration order.
fn sections(f: &mut Fx) -> impl FnMut(usize, &mut dyn ngfxe_emu_state::Visitor) + '_ {
    move |i, v| match i {
        0 => SpaceState {
            view: &mut f.views[0],
            stores: &mut f.stores,
        }
        .visit(v),
        _ => NorSection {
            att: &mut f.devs.nor,
            stores: &mut f.stores,
        }
        .visit(v),
    }
}

/// The Intel row: read-ID and the CFI query, then the burst.
#[test]
fn test_nor_attach_intel_row() {
    let mut f = Fx::new(&INTEL_ROW, true, false).unwrap();
    let row = INTEL_ROW;
    assert_eq!(f.att().nor.cfg.cmdset, Cmdset::Intel);
    f.wr(FLASH_BASE + CMD_OFF, INTEL_READ_ARRAY);
    f.wr(FLASH_BASE + CMD_OFF, INTEL_READ_ARRAY);
    f.wr(FLASH_BASE + CMD_OFF, INTEL_READ_ID);
    assert_eq!(f.att().nor.mode, mode::ID);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF), row.mfr);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF + 2), row.dev);
    // CFI: 'Q' 'R' 'Y' at query words 0x10..0x12, and the pointer the firmware follows.
    f.wr(FLASH_BASE + CMD_OFF, INTEL_CFI_QUERY);
    assert_eq!(f.att().nor.mode, mode::CFI);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF + 0x20), 0x0051);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF + 0x22), 0x0052);
    assert_eq!(f.rd(ALIAS_BASE + CMD_OFF + 0x24), 0x0059);
    let p = u32::from(f.rd(FLASH_BASE + CMD_OFF + 0x2A)) | (u32::from(f.rd(FLASH_BASE + CMD_OFF + 0x2C)) << 8);
    assert_eq!(p, CFI_PRI_WORD);
    assert_eq!(f.rd(FLASH_BASE + CMD_OFF + 2 * p), 0x0050);
    assert_eq!(f.rd(FLASH_BASE + CMD_OFF + 2 * p + 2), 0x0052);
    assert_eq!(f.rd(FLASH_BASE + CMD_OFF + 2 * p + 4), 0x0049);
    assert_eq!(f.rd(FLASH_BASE + CMD_OFF + 2 * p + 0x7A), row.ext);
    f.wr(FLASH_BASE + CMD_OFF, INTEL_READ_ARRAY);
    assert_eq!(f.att().nor.mode, mode::ARRAY);
    assert_eq!(f.rd(FLASH_BASE + 8), 0x1234);
    // Status, then a block erase driven entirely through the bus.
    f.wr(FLASH_BASE + MAIN_SECTOR, INTEL_ERASE_SETUP);
    f.wr(FLASH_BASE + MAIN_SECTOR, INTEL_CONFIRM);
    assert_eq!(f.att().nor.op, op::ERASE);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR) & SR_READY, 0);
    f.tick(T_ERASE);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR) & SR_READY, SR_READY);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR) & SR_ERROR_MASK, 0);
    f.wr(FLASH_BASE + MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR), 0xFFFF);
    // Word program, then read the datum back through the alias.
    f.wr(FLASH_BASE + MAIN_SECTOR, INTEL_PROGRAM1);
    f.wr(FLASH_BASE + MAIN_SECTOR, 0xA5A5);
    f.tick(T_PROGRAM);
    assert_eq!(f.rd(FLASH_BASE + MAIN_SECTOR) & SR_READY, SR_READY);
    f.wr(FLASH_BASE + MAIN_SECTOR, INTEL_READ_ARRAY);
    assert_eq!(f.rd(ALIAS_BASE + MAIN_SECTOR), 0xA5A5);
    assert_eq!(f.att().nor.n_program, 1);
    assert_eq!(f.att().nor.n_erase, 1);

    // The Intel burst: 0x60 then 0x03 at 0x0100319E, word 0x18CF [C].
    let burst_ws = [[1u8, 1], [2, 2]];
    assert!(!f.att().nor.burst_configured);
    f.wr(FLASH_BASE + 0x319E, INTEL_LOCK_SETUP);
    f.wr(FLASH_BASE + 0x319E, INTEL_SET_RCR);
    assert!(f.att().nor.burst_configured);
    assert_eq!(f.att().nor.cfgreg_word, 0x18CF);
    assert_eq!(f.att().n_burst_enable, 1);
    assert_eq!(f.region(FLASH_BASE).ws, burst_ws);
    assert!(f.att().burst_ordering_ok());
}

/// Burst timing from reset with no enable write breaks the ordering until the enable arrives.
#[test]
fn test_burst_ordering_violation() {
    let mut f = Fx::new(&AMD_ROW, true, true).unwrap();
    let _ = f.rd(FLASH_BASE + 8);
    assert!(f.att().burst_ws_installed);
    assert_eq!(f.att().burst_enabled_at_access, NEVER);
    assert!(!f.att().burst_ordering_ok());
    // And it recovers the moment the enable arrives.
    f.wr(FLASH_BASE + 0x2AAA, AMD_UNLOCK1);
    f.wr(FLASH_BASE + 0x1554, AMD_UNLOCK2);
    f.wr(FLASH_BASE + 0x2AAA, AMD_SET_CFGREG);
    assert!(f.att().burst_ordering_ok());
}

/// An attach with an unknown manufacturer is refused.
#[test]
fn test_unknown_manufacturer_is_refused() {
    let bogus = Row {
        mfr: 0x00AB,
        dev: 0x1234,
        ext: 0x0001,
    };
    assert!(matches!(Fx::new(&bogus, false, false), Err(NorError::Unsupported)));
    assert_eq!(NorError::Unsupported.code(), ngfxe_emu_core::ResultCode::ErrUnsupported);
}

// --- the per-build accept tables ----------------------------------------------------------------------------------

/// RH-20 04.08's accept table, its rows in the order the firmware walks them, the terminator left out: the JEDEC
/// `(mfr, dev, ext)` triples (`ext` `0xFFFF` the table's wildcard).
const ACCEPT_0408: [Row; 32] = [
    Row {
        mfr: 0x0001,
        dev: 0x227E,
        ext: 0x0010,
    },
    Row {
        mfr: 0x0001,
        dev: 0x227E,
        ext: 0x0050,
    },
    Row {
        mfr: 0x0001,
        dev: 0x227E,
        ext: 0x0041,
    },
    Row {
        mfr: 0x0001,
        dev: 0x227E,
        ext: 0x0040,
    },
    Row {
        mfr: 0x0001,
        dev: 0x227E,
        ext: 0xFFFF,
    },
    Row {
        mfr: 0x0089,
        dev: 0x8874,
        ext: 0x0002,
    },
    Row {
        mfr: 0x0089,
        dev: 0x8874,
        ext: 0x0003,
    },
    Row {
        mfr: 0x0089,
        dev: 0x8874,
        ext: 0x0098,
    },
    Row {
        mfr: 0x0020,
        dev: 0x88DC,
        ext: 0x0044,
    },
    Row {
        mfr: 0x0020,
        dev: 0x88DC,
        ext: 0xFFFF,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0x0000,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0x00F0,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0x00F2,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0x00F4,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0x00E0,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0x00E2,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0x00E4,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F2,
        ext: 0xFFFF,
    },
    Row {
        mfr: 0x0004,
        dev: 0x227E,
        ext: 0xFFFF,
    },
    Row {
        mfr: 0x0089,
        dev: 0x8876,
        ext: 0x0001,
    },
    Row {
        mfr: 0x0089,
        dev: 0x8876,
        ext: 0x0002,
    },
    Row {
        mfr: 0x0089,
        dev: 0x8876,
        ext: 0xFFFF,
    },
    Row {
        mfr: 0x0089,
        dev: 0x8808,
        ext: 0xFFFF,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x00E0,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x00E4,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x00E8,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x0000,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x00F0,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x00F4,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x00F8,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0x701D,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0x7011,
    },
];

/// RH-20 06.34's accept table, as [`ACCEPT_0408`].
const ACCEPT_0634: [Row; 12] = [
    Row {
        mfr: 0x0001,
        dev: 0x007E,
        ext: 0x7111,
    },
    Row {
        mfr: 0x0001,
        dev: 0x007E,
        ext: 0x711D,
    },
    Row {
        mfr: 0x0001,
        dev: 0x007E,
        ext: 0x711E,
    },
    Row {
        mfr: 0x0001,
        dev: 0x007E,
        ext: 0x712E,
    },
    Row {
        mfr: 0x0001,
        dev: 0x007E,
        ext: 0x712D,
    },
    Row {
        mfr: 0x0001,
        dev: 0x007E,
        ext: 0x7121,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F0,
        ext: 0x00E4,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0x701D,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0x701E,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0x7011,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0x702C,
    },
    Row {
        mfr: 0x00EC,
        dev: 0x22F8,
        ext: 0x7021,
    },
];

/// The flash identity check over every row: attaches a die configured from the row (the attach picks the command set
/// from the manufacturer) and replays the firmware's read-ID. A row whose `ext` is the wildcard 0xFFFF is configured
/// with it cleared.
fn flash_id_check(build: &str, rows: &[Row]) -> (usize, usize) {
    let (mut done, mut st) = (0, 0);
    for r in rows {
        let row = Row {
            ext: if r.ext == 0xFFFF { 0 } else { r.ext },
            ..*r
        };
        let mut f = Fx::new(&row, false, false).unwrap_or_else(|e| panic!("{build}: {e:?}"));
        let now = f.ctx.now;
        let (found, id) = parts::probe_id(&mut f.devs.nor.nor, &mut f.stores, &mut f.ctx.fx, now, CMD_OFF);
        assert_eq!(found, 1, "{build}");
        assert_eq!((id.mfr, id.dev), (row.mfr, row.dev), "{build}");
        if row.mfr == MFR_ST {
            // A known gap in the ID plane, not an endorsement: the firmware takes an ST part's extended id from
            // read-id word 3, which the Intel plane leaves absent, so the discovery hook answers the fault-policy
            // value.
            st += 1;
            assert_eq!(id.ext, 0);
        } else {
            assert_eq!(id.ext, row.ext, "{build}");
        }
        done += 1;
    }
    (done, st)
}

#[test]
fn test_flash_id_check_and_the_command_sets() {
    // The mappings, and the refusals.
    assert_eq!(cmdset_for_mfr(MFR_AMD), Some(Cmdset::Amd));
    assert_eq!(cmdset_for_mfr(MFR_SAMSUNG), Some(Cmdset::Amd));
    assert_eq!(cmdset_for_mfr(MFR_INTEL), Some(Cmdset::Intel));
    assert_eq!(cmdset_for_mfr(0x0000), None, "the accept table's own terminator");
    assert_eq!(cmdset_for_mfr(0xFFFF), None);

    let (r408, r634) = (ACCEPT_0408.to_vec(), ACCEPT_0634.to_vec());
    eprintln!("accept tables: 04.08 rows={}  06.34 rows={}", r408.len(), r634.len());
    assert_eq!((r408.len(), r634.len()), (32, 12), "the tables' rows");
    // Every manufacturer either build accepts has a command set: a row we cannot attach is a row we cannot boot on.
    for r in r408.iter().chain(&r634) {
        assert!(cmdset_for_mfr(r.mfr).is_some(), "accept row {r:?} with no command set");
    }
    // The two rows the sections above use are picked from these tables.
    let amd = r634
        .iter()
        .find(|r| cmdset_for_mfr(r.mfr) == Some(Cmdset::Amd) && r.ext != 0xFFFF)
        .unwrap();
    let intel = r408
        .iter()
        .find(|r| cmdset_for_mfr(r.mfr) == Some(Cmdset::Intel) && r.mfr != MFR_ST && r.ext != 0xFFFF)
        .unwrap();
    assert_eq!((amd.mfr, amd.dev, amd.ext), (AMD_ROW.mfr, AMD_ROW.dev, AMD_ROW.ext));
    assert_eq!(
        (intel.mfr, intel.dev, intel.ext),
        (INTEL_ROW.mfr, INTEL_ROW.dev, INTEL_ROW.ext)
    );

    let (g408, st408) = flash_id_check("RH-20-04.08", &r408);
    let (g634, _) = flash_id_check("RH-20-06.34", &r634);
    eprintln!(
        "  the flash identity check: 04.08 {g408}/{} rows ({st408} ST), 06.34 {g634}/{} rows",
        r408.len(),
        r634.len()
    );
    assert_eq!(g408, r408.len());
    assert_eq!(g634, r634.len());
    assert_eq!(st408, 2, "04.08 carries two ST rows");
}
