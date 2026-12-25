// SPDX-License-Identifier: MPL-2.0

//! The Lead3's views as the node lays them out (LLE mode's instance, `ngfxe-subsys-lead3`'s `Lead3Instance`), over the
//! node's stores, each in the DSP's order but for the NOR and the SDRAM: a memory view (program bytes; data word `w`
//! at byte `2w`) and an I/O view (port `p` at byte `2p`). `ngfxe-subsys-lead3`'s plan takes the UPP's shape (the MCU's
//! PDRAM banks, the boot window in a small bank), which this die's is not, so the node builds the views itself, as
//! TIKU's does.
//!
//! | Region | Program bytes | Store | Role |
//! |---|---|---|---|
//! | internal RAM, 64 K words | 0–`0x1FFFF` but the API RAM's | `dsp-iram` | its own |
//! | API RAM, 4 KiB | data words `0x6000`–`0x67FF` | `api-ram` (the MCU's `API`, [`crate::api`]) | shared |
//! | 32 KiB | `0x040000`–`0x047FFF` ([`RAM40`]) | `dsp-ram40` | its own |
//! | large RAM | `0x800000`–`0x85FFFF` | `dsp-ram`, its top the MCU's `DSP.MEM` | its own below `0x820000`, shared above |
//! | the MCU's SDRAM | `0x860000`–`0xBFFFFF` ([`SDRAM_WINDOW`]) | the SDRAM from `0x060000`, the MCU's byte order | shared, data alone |
//! | flash window | `0xC00000` to the reset page | the NOR die at flash 0, the MCU's byte order | flash, read only |
//! | reset vector's page | `0xFFFF00`–`0xFFFFFF` | the large RAM's page the MCU writes the vector table to | as the large RAM |
//!
//! The numbers of the descriptor's facts ([`facts`]): the internal RAM, the API RAM, the RHEA bus, the flash window;
//! the large RAM's and the 32 KiB's from the program's own copy table \[C:fw\]. The I/O view is the RHEA dual view:
//! port `p` is MCU byte `0x0C140000 + 2p`, each row of the SoC table there reached by both masters at one offset
//! (`io_view`).
//!
//! The large RAM, program bytes `0x800000`–`0x85FFFF` ([`LARGE_RAM`], [`LARGE_RAM_BYTES`]) \[C:fw: 4.0421.4's DSP
//! program, its copy table's destinations there (`0x800100`, `0x800200`, `0x824C08`, `0x8550D8`, `0x840100`) and its
//! sections' end at `0x85D63C`\]. The MCU's window `0x0C030000`–`0x0C06FFFF` is its top 256 KiB, program bytes
//! `0x820000` on ([`MCU_WINDOW_AT`]) \[C:fw: the cellular software's DSP start copies the program's main code section's
//! first 19,208 bytes to `0x0C030100`, whose code is linked at program byte `0x820100`, where the copy table's next
//! record of that section continues it; D: the rest of the window linear\]. Each MCU word holds two DSP words, its
//! halfwords exchanged: the window's backing is laid in big-endian 32-bit cells (`Order::Be32`), as TIKU's windows
//! onto its DSPs' blocks are \[C:fw: the DSP start's copy loops store each flash word's second halfword first, at the
//! lower address; C:run: the vector table and the boot block land in the DSP's order\]. Whether the MCU reaches program
//! bytes `0x800000`–`0x81FFFF` is not read \[U\]: no code of the build reaches `0x0C010000`–`0x0C02FFFF`.
//!
//! The MCU's SDRAM: the DSP sees its byte `x` at program byte `0x800000 + x`, where its own large RAM doesn't cover it
//! \[C:fw: the program makes a data word of a sound buffer's address in the MCU's message as `(a + 0x800000) / 2`
//! (`0x836FC2`, `0x837525`), and a data page has seven bits; C:run: it reads the start-up sound, which the phone's
//! software lays at MCU `0x0A112000` and `0x0A114BC0`, from data words `0x489000` and `0x48A5E0`\]. TIKU's DSPs see
//! theirs by the same sum. The window goes on to the flash window \[R: the megacell tells its memories apart by program
//! address bits 23–22, `ngfxe_ip_upp::lead3mmi`; S: nothing else answers below it\]. A data word there is the MCU's
//! halfword \[C:fw: the program exchanges a block's bytes only where the message's flags ask it (`0x824F2E`); C:run: the
//! start-up sound's don't, and its samples lie in the SDRAM as the MCU's halfwords\]. No code of the DSP's runs there
//! \[C:fw: the program names no address of it\]: a fetch finds nothing ([`fetched`]), for no one tells the core when the
//! MCU writes its memory.
//!
//! The megacell's registers are in the first 96 words of every main data page, the SDRAM window's too (`CORE` in
//! `crate::dsp_bus`) \[R: US 6,658,578 §1.5.12; C:run: the program's interrupt handlers save them through the page its
//! copy into the SDRAM left in MDP05\]. The program's sections leave the first 128 words of the large RAM's pages free
//! (`0x800100`, `0x820100`, `0x840100`) \[C:fw\], and the recorder's, boot's, network's, camera's and card's trials
//! reach no such word of an SDRAM page but through that save \[C:run\].

use alloc::format;
use alloc::vec::Vec;

use ngfxe_desc::{DspBody, DspFlash, ResolvedNode};
use ngfxe_emu_bus::{Backing, Be32, DecodeGeometry, DevId, Fidelity, Region, Rung, Stores, View, kind, widths, words};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_emu_core::{AddrSpace, StoreId, ViewId};
use ngfxe_subsys_lead3::fabric::RheaFacts;
use ngfxe_subsys_lead3::instance::{DspFabricConfig, DspTiming, Layout, Lead3Instance, Role};

use crate::map::BLOCKS;

/// The DSP's map's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the map as read and chosen: the MCU's window linear past the boot block, the RAM below it and the 32 KiB the
    // DSP's alone, the SDRAM from the large RAM's end to the flash window, the flash window to the top of the program
    // space, the reset page an alias of the vector table's page
    Fidelity {
        device: "dsp-map",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The large RAM's first program byte \[C:fw\].
pub const LARGE_RAM: u32 = 0x0080_0000;
/// Its bytes, to the end of the program's sections rounded up to 128 KiB \[C:fw; D\].
pub const LARGE_RAM_BYTES: u32 = 0x6_0000;
/// The large RAM's byte the MCU's window starts at (program byte `0x820000`) \[C:fw; D\].
pub const MCU_WINDOW_AT: u32 = 0x2_0000;

const _: () = assert!(MCU_WINDOW_AT + 0x4_0000 == LARGE_RAM_BYTES);

/// The MCU's SDRAM as the DSP sees it: its first program byte, past the large RAM \[C:fw, C:run; the module doc\].
pub const SDRAM_WINDOW: u32 = LARGE_RAM + LARGE_RAM_BYTES;
/// ... its bytes, to the flash window \[R; S\].
pub const SDRAM_WINDOW_BYTES: u32 = FLASH_WINDOW - SDRAM_WINDOW;
/// ... the SDRAM's byte it starts at: the large RAM covers those before \[D\].
pub const SDRAM_WINDOW_AT: u32 = SDRAM_WINDOW - LARGE_RAM;
/// The flash window's first program byte, as the descriptor has it ([`facts_of`] holds them equal).
pub const FLASH_WINDOW: u32 = 0x00C0_0000;

/// The 32 KiB the DSP keeps at program bytes `0x040000`–`0x047FFF` \[C:fw: its copy table's records 4 and 5 and its
/// stack paint's fourth range land there\]: its own, the MCU's view of it not read \[U\] (no code of the build reaches a
/// place that could be it).
pub const RAM40: u32 = 0x0004_0000;
/// ... its bytes \[C:fw: the paint's range `0x40100`–`0x43FFF` and record 5's `0x44000`–`0x47AC8`; D: 32 KiB\].
pub const RAM40_BYTES: u32 = 0x8000;
/// The reset vector's page, where the core's hardware reset fetches \[C: IVPD `0xFFFF` at reset, SPRU371F §5.5\].
pub const RESET_PAGE: u32 = 0x00FF_FF00;
/// ... its bytes.
pub const RESET_BYTES: u32 = 0x100;
/// ... in the large RAM: the page the MCU writes the vector table to, MCU `0x0C06FF00` \[S: the core's reset fetch
/// reaches that page; its place in the DSP's own map beside the alias is not read, and only the alias matters to the
/// reset\].
pub const RESET_IN_RAM: u32 = 0x5_FF00;
/// The large RAM's bank number, a role of the instance's (the DSP's large RAM is no bank of a table on this die) \[S\].
pub const RAM_BANK: u8 = 1;
/// The SDRAM window's \[S\].
pub const SDRAM_BANK: u8 = 2;
/// The memory view's id (the MCU's is 0) and the I/O view's.
pub const VIEWS: (ViewId, ViewId) = (ViewId(1), ViewId(2));
/// The DSP's timing: the UPP8M boards' (`DspTiming::UPP8M`: the PLL's reference while DSPPLL has no rated lock, its
/// memory waits, the external memory cached) \[S: WD2's memory clock and waits are not read\] (known-limitations row
/// `ngfxe-node-wd2::dsp-timing`).
pub const TIMING: DspTiming = DspTiming::UPP8M;

/// The DSP's stores: its internal RAM, its 32 KiB, its large RAM, the API RAM, the MCU's SDRAM, the NOR die its flash
/// window shows.
#[derive(Copy, Clone, Debug)]
pub struct DspStores {
    /// Its internal RAM.
    pub iram: StoreId,
    /// Its 32 KiB at `0x040000`.
    pub ram40: StoreId,
    /// Its large RAM (the MCU's `DSP.MEM` window's store).
    pub ram: StoreId,
    /// The API RAM.
    pub api: StoreId,
    /// The MCU's SDRAM and its MCU base.
    pub sdram: (StoreId, u32),
    /// The NOR die at flash 0.
    pub nor: StoreId,
}

/// What the views need of the die's descriptor: the internal RAM's bytes, the API RAM, the RHEA bus, the flash window.
#[derive(Copy, Clone, Debug)]
pub struct DspFacts {
    /// The internal RAM's bytes.
    pub iram_bytes: u32,
    /// The API RAM: its program byte, its MCU byte, its bytes.
    pub api: (u32, u32, u32),
    /// The RHEA bus.
    pub rhea: RheaFacts,
    /// The flash window: its first program byte and its bytes, from flash 0.
    pub flash: (u32, u32),
}

/// Whether program byte `b` lies in the DSP's window onto the MCU's SDRAM ([`SDRAM_WINDOW`]).
#[inline(always)]
#[must_use]
pub const fn in_sdram(b: u32) -> bool {
    b.wrapping_sub(SDRAM_WINDOW) < SDRAM_WINDOW_BYTES
}

/// Of the `n` program bytes a fetch found from `a` on, those the DSP may run: the bytes before the SDRAM window, and
/// none from it.
#[inline(always)]
#[must_use]
pub const fn fetched(a: u32, n: usize) -> usize {
    if in_sdram(a) {
        return 0;
    }
    let before = SDRAM_WINDOW.wrapping_sub(a) as usize;
    if n < before { n } else { before }
}

fn err(what: impl Into<alloc::string::String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// The die's one DSP's facts the views need.
///
/// # Errors
///
/// A fact the views need is unknown, or its value does not fit the node's layout.
pub fn facts(n: &ResolvedNode) -> Result<DspFacts, NodeRefusal> {
    let d = n
        .silicon()
        .dsps
        .first()
        .ok_or_else(|| err("the die names no DSP (the WD2 node runs one)"))?;
    facts_of(d)
}

/// [`facts`] of the DSP `d`.
///
/// # Errors
///
/// As [`facts`].
pub fn facts_of(d: &ngfxe_desc::DspFacts) -> Result<DspFacts, NodeRefusal> {
    let DspBody::Lead3Megacell(m) = &d.body else {
        return Err(err(format!("DSP {}'s megacell is not read", d.id)));
    };
    let unknown = |what: &str| err(format!("DSP {}'s {what} is not known", d.id));
    let ram = m.internal_ram.value().ok_or_else(|| unknown("internal RAM"))?;
    let api = m
        .api_ram
        .value()
        .and_then(|w| w.first().copied())
        .ok_or_else(|| unknown("API RAM"))?;
    let api_dsp = api.dsp.ok_or_else(|| unknown("API RAM's DSP address"))?;
    let r = m.rhea.value().ok_or_else(|| unknown("RHEA bus"))?;
    let Some(DspFlash::Window(f)) = m.flash.value() else {
        return Err(unknown("flash window"));
    };
    let fdsp = f.dsp.ok_or_else(|| unknown("flash window's DSP address"))?;
    let iram_bytes = words::byte_of(ram.words);
    if f.mcu != 0 || fdsp != FLASH_WINDOW || api_dsp + api.bytes > iram_bytes || u64::from(r.ports) * 2 > 0x2_0000 {
        return Err(err(format!(
            "DSP {}'s flash window, API RAM or RHEA bus does not fit the node's layout",
            d.id
        )));
    }
    Ok(DspFacts {
        iram_bytes,
        api: (api_dsp, api.mcu, api.bytes),
        rhea: RheaFacts {
            mcu_base: r.mcu_base,
            scale: r.scale,
            ports: r.ports,
        },
        // the window ends below the reset vector's page, which the alias takes
        flash: (fdsp, f.bytes.min(RESET_PAGE - fdsp)),
    })
}

/// The DSP's instance over `stores`, its views as the module doc lays them out: the internal RAM around the API RAM, the
/// 32 KiB, the large RAM (its top the MCU's window), the SDRAM's window, the flash window, the reset vector's page; and
/// the I/O view.
///
/// # Errors
///
/// The views refuse a region.
pub fn instance(f: &DspFacts, s: DspStores, stores: &Stores) -> Result<Lead3Instance, NodeRefusal> {
    let geometry = DecodeGeometry::new(16, 0x0100_0000).ok_or_else(|| err("the DSP view's capacities"))?;
    let io_geometry =
        DecodeGeometry::new(BLOCKS.len(), 0x0002_0000).ok_or_else(|| err("the DSP I/O view's capacities"))?;
    let mut mem = View::<Be32>::with_geometry(VIEWS.0, AddrSpace::Data, geometry);
    let (mut roles, mut mcu_at) = (Vec::new(), Vec::new());
    let mut add = |mem: &mut View<Be32>, r: Region, role: Role, mcu: Option<u32>| {
        let name = r.name;
        mem.add(r, stores)
            .map_err(|e| err(format!("the DSP's region {name}: {e:?}")))?;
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
    let (api_dsp, api_mcu, api_bytes) = f.api;
    // the internal RAM, around the API RAM
    add(
        &mut mem,
        ram("iram", 0, api_dsp, s.iram, 0, Role::Iram),
        Role::Iram,
        None,
    )?;
    add(
        &mut mem,
        ram("api", api_dsp, api_bytes, s.api, 0, Role::Api),
        Role::Api,
        Some(api_mcu),
    )?;
    let hi = api_dsp + api_bytes;
    add(
        &mut mem,
        ram("iram.hi", hi, f.iram_bytes - hi, s.iram, hi, Role::Iram),
        Role::Iram,
        None,
    )?;
    add(
        &mut mem,
        ram("ram40", RAM40, RAM40_BYTES, s.ram40, 0, Role::Iram),
        Role::Iram,
        None,
    )?;
    // the large RAM: its own part, then the top the MCU's window shows
    add(
        &mut mem,
        ram("ram.own", LARGE_RAM, MCU_WINDOW_AT, s.ram, 0, Role::Iram),
        Role::Iram,
        None,
    )?;
    let role = Role::Bank(RAM_BANK);
    let window = LARGE_RAM_BYTES - MCU_WINDOW_AT;
    add(
        &mut mem,
        ram("ram", LARGE_RAM + MCU_WINDOW_AT, window, s.ram, MCU_WINDOW_AT, role),
        role,
        Some(MCU_RAM_WINDOW),
    )?;
    // the MCU's SDRAM past the large RAM, in the MCU's byte order (the bus reads and writes it so, `crate::dsp_bus`)
    let (store, at) = s.sdram;
    let sdram = Role::Bank(SDRAM_BANK);
    add(
        &mut mem,
        ram("sdram", SDRAM_WINDOW, SDRAM_WINDOW_BYTES, store, SDRAM_WINDOW_AT, sdram),
        sdram,
        Some(at.wrapping_add(SDRAM_WINDOW_AT)),
    )?;
    // the flash window: the NOR from 0, read only, in the MCU's byte order (the bus reads it so, `crate::dsp_bus`)
    let (fdsp, fbytes) = f.flash;
    let flash = Region {
        writable: false,
        backing: Some(Backing {
            store: s.nor,
            offset: 0,
        }),
        ..Region::new("flash", fdsp, fbytes, kind::ROM)
    };
    add(&mut mem, flash, Role::Flash, None)?;
    // the reset vector's page: the large RAM's page the MCU writes the vector table to
    add(
        &mut mem,
        ram("reset", RESET_PAGE, RESET_BYTES, s.ram, RESET_IN_RAM, role),
        role,
        Some(MCU_RAM_WINDOW + (RESET_IN_RAM - MCU_WINDOW_AT)),
    )?;
    let n_regions = roles.len();
    let io = io_view(io_geometry, f.rhea, stores)?;
    Lead3Instance::new(Layout {
        mem,
        io,
        roles,
        arm_at: alloc::vec![None; n_regions],
        mcu_at,
        iram: s.iram,
        banks: s.ram,
        rhea: f.rhea,
        flash: (fdsp, 0, fbytes),
        cfg: DspFabricConfig::default(),
    })
    .map(|mut d| {
        d.timing = TIMING;
        d
    })
    .map_err(|e| err(format!("the DSP's layout: {e:?}")))
}

/// Owes the DSP the code in bytes `[off, off + len)` of its large RAM, which another master wrote: the core keeps its
/// bundles decoded, and only its own writes tell it. The reset vector's page shows some of them a second time.
pub(crate) fn owe_code(d: &mut Lead3Instance, off: u32, len: u32) {
    let end = off.saturating_add(len).min(LARGE_RAM_BYTES);
    d.dsp_code.push(LARGE_RAM + off, LARGE_RAM + end);
    let (lo, hi) = (off.max(RESET_IN_RAM), end.min(RESET_IN_RAM + RESET_BYTES));
    if lo < hi {
        d.dsp_code
            .push(RESET_PAGE + (lo - RESET_IN_RAM), RESET_PAGE + (hi - RESET_IN_RAM));
    }
}

/// Owes the DSP the word at program byte `b` of its memory view, which its DMA wrote: as [`owe_code`] in the large RAM,
/// by either of its places.
pub(crate) fn owe_write(d: &mut Lead3Instance, b: u32) {
    let alias = b.wrapping_sub(RESET_PAGE);
    if b.wrapping_sub(LARGE_RAM) < LARGE_RAM_BYTES {
        owe_code(d, b - LARGE_RAM, 2);
    } else if alias < RESET_BYTES {
        owe_code(d, RESET_IN_RAM + alias, 2);
    } else {
        d.dsp_code.push(b, b + 2);
    }
}

/// The MCU's window onto the large RAM: the SoC table's `DSP.MEM` row.
pub(crate) const MCU_RAM_WINDOW: u32 = 0x0C03_0000;

/// The RHEA dual view: each row of the SoC table inside the bus's span at `o = 2p` (port `p` at MCU byte
/// `rhea.mcu_base + 2p`), its device the row's, so both masters reach one model at one offset; the rows no model answers
/// log the DSP's accesses as the MCU's.
fn io_view(geometry: DecodeGeometry, rhea: RheaFacts, stores: &Stores) -> Result<View<Be32>, NodeRefusal> {
    let mut io = View::<Be32>::with_geometry(VIEWS.1, AddrSpace::Io, geometry);
    let span = rhea.ports.saturating_mul(u32::from(rhea.scale));
    for (i, b) in BLOCKS.iter().enumerate() {
        let Some(s) = b.span() else { continue };
        let Some(o) = s.base.checked_sub(rhea.mcu_base).filter(|o| *o < span) else {
            continue;
        };
        let size = s.size.min(span - o);
        let r = Region {
            widths: widths::W16,
            dev: Some(DevId(i as u16)),
            ..Region::new(b.name, o, size, kind::MMIO)
        };
        io.add(r, stores)
            .map_err(|e| err(format!("the DSP's I/O region {}: {e:?}", b.name)))?;
    }
    Ok(io)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A little-endian MCU's SDRAM of the 7610's size, at its base.
    const SDRAM: (u32, u32) = (0x0A00_0000, 0x0100_0000);

    /// The UPP_WD2 v3.2E die's facts give the module doc's layout: the internal RAM around the API RAM at data word
    /// `0x6000`, the 32 KiB, the large RAM's own part and its top at the MCU's window, the MCU's SDRAM from there to the
    /// flash window at `0xC00000`, which reaches the reset page, which shows the large RAM's page the MCU writes the
    /// vector table to; and the I/O view holds DSPMIF at port `0x5800` and the CTSI at `0x8000`, each the SoC table's
    /// row.
    #[test]
    fn the_die_s_facts_lay_the_views_out() {
        let die = &ngfxe_parts::wd2::UPP_WD2_V3_2E;
        let f = facts_of(&die.dsps[0]).expect("the DSP's facts");
        assert_eq!(
            (f.iram_bytes, f.api, f.flash),
            (
                0x2_0000,
                (0xC000, 0x0C10_0000, 0x1000),
                (0xC0_0000, RESET_PAGE - 0xC0_0000)
            )
        );
        let mut stores = Stores::new();
        let mut add = |n, b: u32| stores.add_zeroed(n, b as usize);
        let s = DspStores {
            iram: add("iram", f.iram_bytes),
            ram40: add("ram40", RAM40_BYTES),
            ram: add("ram", LARGE_RAM_BYTES),
            api: add("api", 0x1000),
            sdram: (add("sdram", SDRAM.1), SDRAM.0),
            nor: add("nor", 0x40_0000),
        };
        let d = instance(&f, s, &stores).expect("the views");
        let at = |a: u32| {
            let v = d.mem();
            let r = v.region(v.region_at(a).expect("a region"))?;
            let b = r.backing?;
            Some((r.name, b.store, b.offset + (a - r.base)))
        };
        assert_eq!(at(0xBFFE), Some(("iram", s.iram, 0xBFFE)));
        assert_eq!(at(0xC000), Some(("api", s.api, 0)));
        assert_eq!(at(0xD000), Some(("iram.hi", s.iram, 0xD000)));
        assert_eq!(at(0x4_7FFE), Some(("ram40", s.ram40, 0x7FFE)));
        assert_eq!(at(0x80_0100), Some(("ram.own", s.ram, 0x100)));
        assert_eq!(at(0x82_0100), Some(("ram", s.ram, 0x2_0100)));
        assert_eq!(at(0xC0_A002), Some(("flash", s.nor, 0xA002)));
        assert_eq!(at(RESET_PAGE), Some(("reset", s.ram, RESET_IN_RAM)));
        assert_eq!(
            (at(0x86_0000), at(0x91_2000), at(0xBF_FFFE)),
            (
                Some(("sdram", s.sdram.0, 0x6_0000)),
                Some(("sdram", s.sdram.0, 0x11_2000)),
                Some(("sdram", s.sdram.0, 0x3F_FFFE))
            ),
            "the SDRAM past the large RAM, to the flash window"
        );
        assert_eq!(
            d.mem_region_peek(0x91_2000).and_then(|i| d.mcu_of(i, 0x91_2000)),
            Some(0x0A11_2000),
            "the MCU's address of a byte there"
        );
        let io = d.io_view();
        let row = |p: u32| io.region(io.region_at(words::byte_of(p))?).map(|r| r.name);
        assert_eq!(
            (row(0x5800), row(0x8000), row(0)),
            (Some("DSPMIF"), Some("CTSI"), Some("RHEA"))
        );
    }
}
