// SPDX-License-Identifier: MPL-2.0

//! Building the DSP's views, from a plan or from a node's own layout.

use alloc::format;

use ngfxe_emu_bus::{Backing, Region, Stores, kind, widths, words};
use ngfxe_emu_core::AddrSpace;

use super::*;
use crate::fabric::{BankExt, Plan, Refused, refuse};

/// The backing of MCU bytes `[mcu, mcu + bytes)`, which must lie inside one region of the MCU's view.
fn backing_of(mcu_view: &View, mcu: u32, bytes: u32, what: &str) -> Result<(Backing, bool), Refused> {
    let r = mcu_view
        .region_at(mcu)
        .and_then(|i| mcu_view.region(i))
        .ok_or_else(|| refuse(format!("{what}: no MCU region at 0x{mcu:08X}")))?;
    if u64::from(mcu) + u64::from(bytes) > u64::from(r.base) + u64::from(r.size) {
        return Err(refuse(format!(
            "{what}: MCU 0x{mcu:08X}+0x{bytes:X} runs past region {}",
            r.name
        )));
    }
    let b = r
        .backing
        .ok_or_else(|| refuse(format!("{what}: MCU region {} has no backing", r.name)))?;
    Ok((
        Backing {
            store: b.store,
            offset: b.offset + (mcu - r.base),
        },
        r.exec_ok,
    ))
}

impl Lead3Instance {
    /// Builds the DSP's views over the node's stores: each window of `plan` resolved through the MCU's view (built
    /// first, with the bank windows), the internal RAM on `iram`, the small banks on `banks`.
    ///
    /// # Errors
    ///
    /// A window the MCU's view does not back; two windows that overlap; a region the view refuses.
    pub fn build(
        plan: &Plan,
        cfg: DspFabricConfig,
        mcu_view: &View,
        stores: &Stores,
        iram: StoreId,
        banks: StoreId,
        reset_page: u32,
    ) -> Result<Lead3Instance, Refused> {
        let mut mem = View::<Be32>::with_geometry(MEM_VIEW, AddrSpace::Data, mcu_view.geometry());
        let io = View::<Be32>::with_geometry(IO_VIEW, AddrSpace::Io, mcu_view.geometry());
        let mut roles = Vec::new();
        let mut arm_at = Vec::new();
        let mut mcu_at = Vec::new();
        let mut add = |mem: &mut View,
                       name: &'static str,
                       base: u32,
                       size: u32,
                       b: Backing,
                       role: Role,
                       (arm, mcu): (Option<u32>, Option<u32>)| {
            let r = Region {
                widths: widths::ALL,
                writable: role != Role::Flash,
                notify: role.shared(),
                backing: Some(b),
                ..Region::new(
                    name,
                    base,
                    size,
                    if role == Role::Flash { kind::ROM } else { kind::RAM },
                )
            };
            mem.add(r, stores)
                .map_err(|e| refuse(format!("the DSP's region {name} at 0x{base:06X} ({e:?})")))?;
            roles.push(role);
            arm_at.push(arm);
            mcu_at.push(mcu);
            Ok::<(), Refused>(())
        };
        let map = &plan.map;
        // the internal RAM, around the API RAM's window where it lies inside
        let iram_bytes = words::byte_of(map.iram_words);
        let api = map
            .api_ram
            .iter()
            .find(|w| w.dsp.is_some())
            .ok_or_else(|| refuse("no API RAM window has a known DSP address"))?;
        let api_dsp = api.dsp.unwrap_or(0);
        let (api_b, _) = backing_of(mcu_view, api.mcu, api.bytes, "the API RAM")?;
        let iram_back = |off| Backing {
            store: iram,
            offset: off,
        };
        let own = (None, None);
        let api_at = (None, Some(api.mcu));
        if api_dsp < iram_bytes {
            add(&mut mem, "iram", 0, api_dsp, iram_back(0), Role::Iram, own)?;
            add(&mut mem, "api", api_dsp, api.bytes, api_b, Role::Api, api_at)?;
            let hi = api_dsp + api.bytes;
            if hi < iram_bytes {
                add(&mut mem, "iram.hi", hi, iram_bytes - hi, iram_back(hi), Role::Iram, own)?;
            }
        } else {
            add(&mut mem, "iram", 0, iram_bytes, iram_back(0), Role::Iram, own)?;
            add(&mut mem, "api", api_dsp, api.bytes, api_b, Role::Api, api_at)?;
        }
        // the banks
        let mut exts: Vec<BankExt> = plan.big.iter().chain(plan.small.iter()).copied().collect();
        exts.sort_by_key(|e| e.dsp);
        for e in &exts {
            let (b, exec) = backing_of(mcu_view, e.mcu, e.bytes, "a bank")?;
            let name = BANK_NAMES.get(usize::from(e.number)).copied().unwrap_or("bank");
            add(
                &mut mem,
                name,
                e.dsp,
                e.bytes,
                b,
                Role::Bank(e.number),
                (exec.then_some(e.mcu), Some(e.mcu)),
            )?;
        }
        // the alias: the boot window at the reset vector's page, or the whole small bank that holds it (the top bank)
        let boot_bank = plan
            .small
            .iter()
            .find(|e| plan.boot.base >= e.mcu && plan.boot.base - e.mcu < e.bytes);
        let (alias_dsp, alias_mcu, alias_bytes) = match boot_bank {
            Some(e) if cfg.top_bank => {
                let below = plan.boot.base - e.mcu;
                let dsp = reset_page
                    .checked_sub(below)
                    .ok_or_else(|| refuse("the top bank: the reset vector's page is below its bank's start"))?;
                (dsp, e.mcu, e.bytes)
            }
            None if cfg.top_bank => return Err(refuse("the top bank: no small bank holds the boot window")),
            _ => (reset_page, plan.boot.base, plan.boot.bytes),
        };
        // the NOR executed in place, up to the alias when there is one
        let (fdsp, fmcu) = (map.flash.dsp.unwrap_or(0), map.flash.mcu);
        let fr = mcu_view
            .region_at(fmcu)
            .and_then(|i| mcu_view.region(i))
            .ok_or_else(|| refuse(format!("the flash window: no MCU region at 0x{fmcu:08X}")))?;
        let die_left = (u64::from(fr.base) + u64::from(fr.size)).saturating_sub(u64::from(fmcu));
        let mut fbytes = u64::from(map.flash.bytes).min(die_left);
        if cfg.boot_alias && u64::from(alias_dsp) < u64::from(fdsp) + fbytes && alias_dsp >= fdsp {
            fbytes = u64::from(alias_dsp - fdsp);
        }
        let (fb, _) = backing_of(mcu_view, fmcu, fbytes as u32, "the flash window")?;
        add(
            &mut mem,
            "flash",
            fdsp,
            fbytes as u32,
            fb,
            Role::Flash,
            (None, Some(fmcu)),
        )?;
        if cfg.boot_alias {
            let (bb, _) = backing_of(mcu_view, alias_mcu, alias_bytes, "the boot window")?;
            let bank = boot_bank.map_or(0, |e| e.number);
            add(
                &mut mem,
                "boot-alias",
                alias_dsp,
                alias_bytes,
                bb,
                Role::Bank(bank),
                (None, Some(alias_mcu)),
            )?;
        }
        Ok(Lead3Instance {
            views: [mem, io],
            roles,
            arm_at,
            mcu_at,
            reg_log: None,
            steps: None,
            iram,
            banks,
            rhea: map.rhea,
            foreign: [Foreign::default(); 16],
            announced: 0,
            n_flash_fetch_busy: 0,
            n_flash_read_busy: 0,
            bus_errors: Vec::new(),
            reads_on: false,
            read_on: Vec::new(),
            dsp_code: CodeWrites::default(),
            arm_code: CodeWrites::default(),
            flash: (fdsp, fmcu, fbytes as u32),
            cfg,
            timing: DspTiming::UPP8M,
            wait: 0,
            fast_return: false,
            rings: RingsGate::Off,
            n_stalled: 0,
            events: 0,
            ahead: None,
            nop_wait: NopKnob { pass: true, gate: true },
            nop_park: u64::MAX,
            poll: PollHint::default(),
            io_memo: [IoMemo::EMPTY; IO_MEMO],
            mem_memo: IoMemo::EMPTY,
        })
    }

    /// An instance over views a node laid out itself (two DSPs on one dual-port store, each with an API RAM): untimed
    /// ([`DspTiming::NONE`]), the rings' gate off.
    ///
    /// # Errors
    ///
    /// The roles or the MCU addresses are not one per memory region.
    pub fn new(layout: Layout) -> Result<Lead3Instance, Refused> {
        let n = layout.mem.regions().len();
        if layout.roles.len() != n || layout.arm_at.len() != n || layout.mcu_at.len() != n {
            return Err(refuse(format!(
                "the DSP's layout: {n} memory region(s), {} role(s), {} ARM and {} MCU address(es)",
                layout.roles.len(),
                layout.arm_at.len(),
                layout.mcu_at.len()
            )));
        }
        Ok(Lead3Instance {
            views: [layout.mem, layout.io],
            roles: layout.roles,
            arm_at: layout.arm_at,
            mcu_at: layout.mcu_at,
            reg_log: None,
            steps: None,
            iram: layout.iram,
            banks: layout.banks,
            rhea: layout.rhea,
            foreign: [Foreign::default(); 16],
            announced: 0,
            n_flash_fetch_busy: 0,
            n_flash_read_busy: 0,
            bus_errors: Vec::new(),
            reads_on: false,
            read_on: Vec::new(),
            dsp_code: CodeWrites::default(),
            arm_code: CodeWrites::default(),
            flash: layout.flash,
            cfg: layout.cfg,
            timing: DspTiming::NONE,
            wait: 0,
            fast_return: false,
            rings: RingsGate::Off,
            n_stalled: 0,
            events: 0,
            ahead: None,
            nop_wait: NopKnob { pass: true, gate: true },
            nop_park: u64::MAX,
            poll: PollHint::default(),
            io_memo: [IoMemo::EMPTY; IO_MEMO],
            mem_memo: IoMemo::EMPTY,
        })
    }
}

/// A DSP's views as a node lays them out itself ([`Lead3Instance::new`]).
#[derive(Debug)]
pub struct Layout {
    /// Its memory view (program bytes; data word `w` at byte `2w`).
    pub mem: View<Be32>,
    /// Its I/O view (port `p` at byte `2p`).
    pub io: View<Be32>,
    /// Each memory region's role.
    pub roles: Vec<Role>,
    /// Each memory region's first byte as an MCU address the ARM executes, if any.
    pub arm_at: Vec<Option<u32>>,
    /// Each memory region's first byte as an MCU address, if the MCU reaches it.
    pub mcu_at: Vec<Option<u32>>,
    /// The internal RAM's store.
    pub iram: StoreId,
    /// The shared banks' store (holding the boot window, if any).
    pub banks: StoreId,
    /// Its RHEA bus.
    pub rhea: RheaFacts,
    /// Its flash window: first program byte, first MCU byte, size (all 0 for none).
    pub flash: (u32, u32, u32),
    /// How it was built.
    pub cfg: DspFabricConfig,
}
