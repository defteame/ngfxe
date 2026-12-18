// SPDX-License-Identifier: MPL-2.0

//! The two DSPs' sides of the fabric: each DSP is a Lead3 instance (`ngfxe-subsys-lead3`) with a memory view (program
//! bytes; data word `w` at byte `2w`) and an I/O view (port `p` at byte `2p`) over the node's stores.
//!
//! A DSP's memory, in program bytes \[C:fw: the loaders' copies and the hand-over's destinations; the internal RAM's
//! size from the descriptors\]:
//!
//! | Region | Where | Store | Role |
//! |---|---|---|---|
//! | internal RAM, 80 K words | from 0 | `iram` | own |
//! | the block the MCU's window shows | `0x800000`: C-DSP 256 KiB, A-DSP 288 KiB ([`BLOCK_BYTES`]) | the DSP's window (`cdsp`, `adsp`) | shared where the MCU reaches it |
//! | flash window | `0xE00000`, 2 MiB less the reset page | the NOR at the DSP's `SCR` nibble × 2 MiB | flash, read only |
//! | the MCU's SDRAM from 4 MiB | `0xC00000`, 2 MiB ([`SDRAM_WINDOW`]) | SDRAM from `0x400000`, MCU byte order | shared with the MCU |
//! | API RAM, 4 KiB | data word `0x16000` ([`API_RAM`]) | the MCU's API RAM (`api.c`, `api.a`) | shared with the MCU |
//! | shared RAM, 64 KiB | data word `0x200000` ([`SHARED_RAM`]) | `dsp.shared` | shared by both DSPs |
//! | reset vector page | `0xFFFF00`–`0xFFFFFF` | the block's `+0xFF00` | as the block |
//!
//! - The block: the MCU writes a DSP's vector record, boot block and descriptor through its swapped window
//!   (`crate::map`'s `CDSP_WINDOW`, `ADSP_LO`, `ADSP_HI`), and the loaders copy code beyond it, from `0x8300C0` (the
//!   A-DSP's up to `0x8401CC`) \[D\].
//! - The reset page: the core's reset fetches its vector at `0xFFFF00` (IVPD `0xFFFF`), and the MCU writes the vector
//!   record at `0x80FF00` \[D: an alias, the UPP's reading; a reset IVPD of `0x80FF` fetches the same bytes\].
//! - The API RAMs: the UPP megacell's word `0x6000`, on page 1 \[C:fw: the MCU's mailbox table names C-DSP API bytes
//!   `0x5F0` and `0xFF0`–`0xFFE`, A-DSP bytes `0x3E8`, `0x7D0`–`0x7DC`, `0x800` and `0x814`; the DSPs' code reaches
//!   words `0x162F8`, `0x167F8`–`0x167FF` and `0x163E8`–`0x163EB`; the RAM test covers `0x16000`–`0x167FF`\]. The MCU
//!   sees the DSP's words byte-swapped \[D\].
//! - The shared RAM \[D\]: out of the MCU's reach. The A-DSP keeps a second mailbox there, the C-DSP's (from word
//!   `0x200080`, cursors at `0x200468`–`0x20046B`, `crate::mail::DSPS`); the C-DSP's loader fills words from
//!   `0x20046E` and its code reaches `0x2041CC`. Its size is the smallest bank that holds that \[S\]; an access past
//!   it prints a line ([`PastReach`](crate::dsp_bus::PastReach)).
//! - The flash window follows the DSP's nibble of `SCR` ([`flash_offset`]), which the MCU sets to 4 at each cold start
//!   \[C:run\].
//!
//! The I/O view is the RHEA dual view: port `p` is MCU byte `mcu_base + 2p` of the DSP's RHEA window (`RheaMap`: the
//! C-DSP's at `0x0C300000`, the A-DSP's at `0x0C340000`), over the blocks in the window's pages and the 2G body, which
//! both windows show at `+0x8000` \[D: the descriptors; the MCU uses the body through the A-DSP's window and once
//! through the C-DSP's\].

use alloc::format;
use alloc::vec::Vec;

use ngfxe_desc::{DspBody, ResolvedNode};
use ngfxe_emu_bus::{Backing, Be32, DecodeGeometry, DevId, Fidelity, Region, Rung, Stores, View, kind, widths};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::{AddrSpace, StoreId, ViewId};
use ngfxe_subsys_lead3::fabric::RheaFacts;
use ngfxe_subsys_lead3::instance::{DspFabricConfig, DspTiming, Layout, Lead3Instance, Role};

use crate::map::{self, BLOCKS};

/// The DSPs' views' known-limitations rows.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the shared RAM's size is a reading (`SHARED_BYTES`)
    Fidelity {
        device: "dsp-shared-ram",
        rung: Rung::L0,
        target: Rung::L1,
    },
    // memory waits: the UPP's numbers (`TIMING`)
    Fidelity {
        device: "dsp-timing",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The block the MCU's window shows: its first program byte \[D\].
pub const BLOCK_BASE: u32 = 0x0080_0000;
/// ... and its bytes, the C-DSP's then the A-DSP's \[D: the C-DSP's loaders copy up to `0x83F000`; the A-DSP bounds
/// its far copies by data pages `0x40` and `0x41` and words `0x420080`–`0x423FFF` (`0x020976`), and copies there at its
/// first mail \[C:fw, C:run: 05.50\]\].
pub const BLOCK_BYTES: [u32; 2] = [0x4_0000, 0x4_8000];
/// The flash window's first program byte \[C:fw\].
pub const FLASH_BASE: u32 = 0x00E0_0000;
/// The MCU's SDRAM as a DSP sees it: program bytes from `0xC00000` (data words from `0x600000`) are the SDRAM from its
/// 4 MiB (MCU `0x0A400000`), data word `w` the MCU's halfword at byte `2w` \[C:fw: 05.50's music server lays the
/// A-DSP's buffer at `0x0A4A0000`–`0x0A513000` (`0xB8ECC`) and passes its address as `(a − 0x0A400000) / 2`
/// (`0xB8F28`), which the A-DSP's MIDI server reads at `0x600000` plus that word; C:run: the start-up tune's MIDI file
/// is at `0x0A4A0FD4` (`MThd` reads as A-DSP words `0x4D54 0x6864`), the song's and the application's descriptors at
/// `0x0A4A15B8` and `0x0A4A03D4`\]. It fills the 2 MiB below the flash window \[S: the A-DSP checks a source against
/// word `0x680000`, 1 MiB, and the arena reaches past it\].
pub const SDRAM_WINDOW: u32 = 0x00C0_0000;
/// ... its bytes \[S\].
pub const SDRAM_WINDOW_BYTES: u32 = 0x20_0000;
/// ... its first SDRAM byte (MCU `0x0A400000`) \[C:fw\].
pub const SDRAM_WINDOW_AT: u32 = 0x40_0000;
/// A nibble of `SCR` counts the NOR in these \[C:fw\].
pub const FLASH_UNIT: u32 = 0x20_0000;
/// The reset vector's page, where the core's hardware reset fetches \[C: IVPD `0xFFFF`\].
pub const RESET_PAGE: u32 = 0x00FF_FF00;
/// ... its bytes.
pub const RESET_BYTES: u32 = 0x100;
/// ... in the block (`0x80FF00`, where the MCU writes the vector record \[C:fw\]).
pub const RESET_IN_BLOCK: u32 = 0xFF00;
/// The flash window's bytes: 2 MiB, less the reset page at its top.
pub const FLASH_BYTES: u32 = RESET_PAGE - FLASH_BASE;
/// Each DSP's API RAM: its first program byte \[C:fw: see the module doc\].
pub const API_RAM: u32 = 0x0002_C000;
/// The RAM the two DSPs share: its first program byte \[D: see the module doc\].
pub const SHARED_RAM: u32 = 0x0040_0000;
/// ... its bytes \[S\].
pub const SHARED_BYTES: u32 = 0x1_0000;
/// ... the words the firmware is seen to reach, from the start \[C:fw: the C-DSP's word `0x2041CC`\].
pub const SHARED_SEEN_WORDS: u32 = 0x41CD;
/// Each DSP's timing: the UPP8M boards' waits (`DspTiming::UPP8M`) with no bypass clock, as the DSP PLL locks before
/// either release \[C:run: 05.50\] \[S: TIKU's memory clock and NOR access time are unread; the memory controller's
/// flash word `0x10222023` names no field the register tool gives\] (known-limitations row
/// `ngfxe-node-tiku::dsp-timing`). With it, 05.50's DSPs first idle at step 15.50 M \[C:run\] (untimed: 13.69 M and
/// 13.76 M).
pub const TIMING: DspTiming = DspTiming {
    bypass: false,
    ..DspTiming::UPP8M
};
/// The bank of the block's MCU-reached parts \[S\].
pub const BLOCK_BANK: u8 = 1;
/// The shared RAM's bank \[S\].
pub const SHARED_BANK: u8 = 2;
/// The SDRAM window's bank ([`SDRAM_WINDOW`]) \[S\].
pub const SDRAM_BANK: u8 = 3;
/// The 2G body's offset in each DSP's RHEA window \[D\].
pub const BODY: u32 = 0x8000;
/// The 2G body's end there, past its last block.
pub const BODY_END: u32 = 0xA000;
/// Each DSP's internal RAM store, in bytes: the C55x translator's 80 K-word preset window; the RAM is its first
/// 160 KiB.
pub const IRAM_STORE: usize = 0x4_0000;
/// The 2G body's MCU base (`CTSI`, through the A-DSP's window).
const BODY_MCU: u32 = 0x0C34_8000;
/// The A-DSP's RHEA window's base \[C:fw: the image's linker region table\].
const A_RHEA: u32 = 0x0C34_0000;

/// The C-DSP's index in the node's pair.
pub const CDSP: usize = 0;
/// The A-DSP's index in the node's pair.
pub const ADSP: usize = 1;

/// `SCR`'s nibble of DSP `k`: the C-DSP's bits 24–27, the A-DSP's 28–31 \[C:run: the starts' `SCR.CLEAR`/`SET`\].
#[must_use]
pub const fn nibble_shift(k: usize) -> u32 {
    if k == CDSP { 24 } else { 28 }
}

/// The NOR offset DSP `k`'s flash window shows for `SCR`'s value `scr`.
#[must_use]
pub const fn flash_offset(scr: u32, k: usize) -> u32 {
    ((scr >> nibble_shift(k)) & 0xF) * FLASH_UNIT
}

/// The views' ids: DSP `k`'s memory view `2k + 1`, its I/O view `2k + 2` (the MCU's is 0).
#[must_use]
pub const fn view_ids(k: usize) -> (ViewId, ViewId) {
    (ViewId(1 + 2 * k as u8), ViewId(2 + 2 * k as u8))
}

/// One DSP's stores (and the SDRAM's MCU base), from the builder.
#[derive(Copy, Clone, Debug)]
pub struct DspStores {
    /// Its internal RAM.
    pub iram: StoreId,
    /// Its block (the MCU's window's store).
    pub block: StoreId,
    /// The NOR.
    pub nor: StoreId,
    /// Its API RAM (shared with the MCU).
    pub api: StoreId,
    /// The RAM the two DSPs share.
    pub shared: StoreId,
    /// The MCU's SDRAM and its MCU base.
    pub sdram: (StoreId, u32),
}

/// The MCU's windows onto DSP `k`'s block: (block offset, MCU byte, length) \[D: the hand-over's destinations against
/// the DSPs' addresses\].
fn mcu_windows(k: usize) -> &'static [(u32, u32, u32)] {
    const C: [(u32, u32, u32); 1] = [(0, map::CDSP_WINDOW, map::CDSP_WINDOW_BYTES)];
    const A: [(u32, u32, u32); 2] = [
        (0, map::ADSP_LO, map::ADSP_PIECE),
        (map::ADSP_PIECE, map::ADSP_HI, map::ADSP_PIECE),
    ];
    if k == CDSP { &C } else { &A }
}

fn err(what: impl Into<alloc::string::String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// DSP `k`'s internal RAM size (bytes) and RHEA window, from the descriptors.
fn facts(n: &ResolvedNode, k: usize) -> Result<(u32, RheaFacts), NodeRefusal> {
    let dsps = n.silicon().dsps;
    let d = dsps
        .get(k)
        .ok_or_else(|| err(format!("the die names no DSP {k} (the TIKU node runs two)")))?;
    let DspBody::Lead3Megacell(m) = &d.body else {
        return Err(err(format!("DSP {}'s megacell is not read", d.id)));
    };
    let ram = m
        .internal_ram
        .value()
        .ok_or_else(|| err(format!("DSP {}'s internal RAM is not known", d.id)))?;
    let r = m
        .rhea
        .value()
        .ok_or_else(|| err(format!("DSP {}'s RHEA window is not known", d.id)))?;
    let bytes = ram.words.saturating_mul(2);
    if bytes as usize > IRAM_STORE || u64::from(r.ports) * u64::from(r.scale) > 0x2_0000 {
        return Err(err(format!(
            "DSP {}'s internal RAM or RHEA window outgrows the node's",
            d.id
        )));
    }
    Ok((
        bytes,
        RheaFacts {
            mcu_base: r.mcu_base,
            scale: r.scale,
            ports: r.ports,
        },
    ))
}

/// DSP `k`'s instance over `stores`.
///
/// # Errors
///
/// A fact the views need is unknown, or the views refuse a region.
pub fn instance(n: &ResolvedNode, k: usize, s: DspStores, stores: &Stores) -> Result<Lead3Instance, NodeRefusal> {
    let (iram_bytes, rhea) = facts(n, k)?;
    let geometry = DecodeGeometry::new(16, 0x0100_0000).ok_or_else(|| err("the DSP views' capacities"))?;
    let io_geometry =
        DecodeGeometry::new(BLOCKS.len(), 0x0002_0000).ok_or_else(|| err("the DSP I/O views' capacities"))?;
    let (mem_id, io_id) = view_ids(k);
    let mut mem = View::<Be32>::with_geometry(mem_id, AddrSpace::Data, geometry);
    let (mut roles, mut mcu_at) = (Vec::new(), Vec::new());
    let mut add = |mem: &mut View<Be32>, r: Region, role: Role, mcu: Option<u32>| {
        let name = r.name;
        mem.add(r, stores)
            .map_err(|e| err(format!("DSP {k}'s region {name}: {e:?}")))?;
        roles.push(role);
        mcu_at.push(mcu);
        Ok::<(), NodeRefusal>(())
    };
    let ram = |name, base, size, store, offset, role: Role| Region {
        widths: widths::ALL,
        notify: role.shared(),
        backing: Some(Backing { store, offset }),
        ..Region::new(name, base, size, kind::RAM)
    };
    add(
        &mut mem,
        ram("iram", 0, iram_bytes, s.iram, 0, Role::Iram),
        Role::Iram,
        None,
    )?;
    // the block: a bank where the MCU reaches it, the DSP's own elsewhere
    let mut at = 0;
    for &(off, mcu, bytes) in mcu_windows(k) {
        if off > at {
            add(
                &mut mem,
                ram("block.own", BLOCK_BASE + at, off - at, s.block, at, Role::Iram),
                Role::Iram,
                None,
            )?;
        }
        let role = Role::Bank(BLOCK_BANK);
        add(
            &mut mem,
            ram("block", BLOCK_BASE + off, bytes, s.block, off, role),
            role,
            Some(mcu),
        )?;
        at = off + bytes;
    }
    if at < BLOCK_BYTES[k] {
        add(
            &mut mem,
            ram(
                "block.own",
                BLOCK_BASE + at,
                BLOCK_BYTES[k] - at,
                s.block,
                at,
                Role::Iram,
            ),
            Role::Iram,
            None,
        )?;
    }
    // the flash window, at the NOR's start until `SCR` moves it (`sync_flash`)
    let flash = Region {
        writable: false,
        backing: Some(Backing {
            store: s.nor,
            offset: 0,
        }),
        ..Region::new("flash", FLASH_BASE, FLASH_BYTES, kind::ROM)
    };
    add(&mut mem, flash, Role::Flash, None)?;
    // the SDRAM window: a bank the MCU sees; the node handles its byte order (`crate::dsp_bus`)
    let role = Role::Bank(SDRAM_BANK);
    add(
        &mut mem,
        ram(
            "sdram",
            SDRAM_WINDOW,
            SDRAM_WINDOW_BYTES,
            s.sdram.0,
            SDRAM_WINDOW_AT,
            role,
        ),
        role,
        Some(s.sdram.1.wrapping_add(SDRAM_WINDOW_AT)),
    )?;
    // the API RAM, shared with the MCU
    let api_mcu = if k == CDSP { map::API_CDSP } else { map::API_ADSP };
    add(
        &mut mem,
        ram("api", API_RAM, map::API_BYTES, s.api, 0, Role::Api),
        Role::Api,
        Some(api_mcu),
    )?;
    // the shared RAM: a bank, so each DSP sees the other's writes
    let role = Role::Bank(SHARED_BANK);
    add(
        &mut mem,
        ram("shared", SHARED_RAM, SHARED_BYTES, s.shared, 0, role),
        role,
        None,
    )?;
    // the reset page: the block's `+0xFF00`, at its MCU address
    let reset_mcu = mcu_windows(k)
        .iter()
        .find(|w| RESET_IN_BLOCK >= w.0 && RESET_IN_BLOCK - w.0 < w.2)
        .map(|w| w.1 + (RESET_IN_BLOCK - w.0));
    let role = Role::Bank(BLOCK_BANK);
    add(
        &mut mem,
        ram("reset", RESET_PAGE, RESET_BYTES, s.block, RESET_IN_BLOCK, role),
        role,
        reset_mcu,
    )?;
    let n_regions = roles.len();
    let io = io_view(io_id, io_geometry, rhea, stores)?;
    Lead3Instance::new(Layout {
        mem,
        io,
        roles,
        arm_at: alloc::vec![None; n_regions],
        mcu_at,
        iram: s.iram,
        banks: s.block,
        rhea,
        flash: (FLASH_BASE, 0, FLASH_BYTES),
        cfg: DspFabricConfig::default(),
    })
    .map(|mut d| {
        d.timing = TIMING;
        d
    })
    .map_err(|e| err(format!("DSP {k}'s layout: {e:?}")))
}

/// The RHEA dual view for window `rhea`: the node's blocks inside the window and the 2G body at `+0x8000`, port `p` at
/// `o = 2p`.
fn io_view(id: ViewId, geometry: DecodeGeometry, rhea: RheaFacts, stores: &Stores) -> Result<View<Be32>, NodeRefusal> {
    let mut io = View::<Be32>::with_geometry(id, AddrSpace::Io, geometry);
    let span = rhea.ports.saturating_mul(u32::from(rhea.scale));
    for (i, b) in BLOCKS.iter().enumerate() {
        let o = if b.base.wrapping_sub(BODY_MCU) < BODY_END - BODY {
            // the body, whichever window the MCU's map names it in
            BODY + (b.base - BODY_MCU)
        } else {
            let o = b.base.wrapping_sub(rhea.mcu_base);
            // the window's own pages; the body is placed above
            if o >= span || (BODY..BODY_END).contains(&o) {
                continue;
            }
            o
        };
        let r = Region {
            widths: widths::W16,
            dev: Some(DevId(i as u16)),
            ..Region::new(b.name, o, b.size, kind::MMIO)
        };
        io.add(r, stores)
            .map_err(|e| err(format!("a DSP's I/O region {}: {e:?}", b.name)))?;
    }
    // the A-DSP's RHEA bridge at port 0, as the C-DSP's (`crate::devs::id::RHEA_ADSP`)
    if rhea.mcu_base == A_RHEA {
        let r = Region {
            widths: widths::W16,
            dev: Some(crate::devs::id::RHEA_ADSP),
            ..Region::new("RHEA.ADSP", 0, ngfxe_ip_lead3::rhea::SIZE, kind::MMIO)
        };
        io.add(r, stores)
            .map_err(|e| err(format!("the A-DSP's RHEA bridge: {e:?}")))?;
        // its transfer block at port 0x1800 (`crate::xfer`)
        let r = Region {
            widths: widths::W16,
            dev: Some(crate::devs::id::XFER_ADSP),
            ..Region::new(
                "XFER.ADSP",
                u32::from(ngfxe_ip_tiku::xfer::FIRST_PORT) * 2,
                ngfxe_ip_tiku::xfer::SIZE,
                kind::MMIO,
            )
        };
        io.add(r, stores)
            .map_err(|e| err(format!("the A-DSP's transfer block: {e:?}")))?;
    }
    Ok(io)
}
