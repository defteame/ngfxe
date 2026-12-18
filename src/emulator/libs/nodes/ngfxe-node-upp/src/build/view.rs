// SPDX-License-Identifier: MPL-2.0

//! The MCU's view, the one fabric's DSP views, the code pages' reach, the board's levels and the device behind each
//! block of the map.

use super::*;

/// The MCU's view in registration order, then the vectors. In the one fabric the HLE map's first two windows (PDRAM
/// and the 256-byte DSP window) become the MCU's PDRAM in executable pieces and its windows onto the big banks and the
/// small banks' run ([`BankWindows`]); the rest is as in the HLE map (`MemoryMap::Hle`).
pub(super) fn map_view(fab: &mut Fab, bf: &BoardFacts, plan: Option<&Plan>) -> Result<(), NodeRefusal> {
    let ids = fab.ids;
    let ram = |name, base, size, store, offset, exec| Region {
        exec_ok: exec,
        backing: Some(Backing { store, offset }),
        ..Region::new(name, base, size, kind::RAM)
    };
    let mut first: Vec<Region> = Vec::new();
    match plan {
        None => {
            first.push(ram("pdram", bf.pdram.base, bf.pdram.bytes, ids.pdram, 0, true));
            first.push(ram("dspwin", bf.dspwin.base, bf.dspwin.bytes, ids.dspwin, 0, false));
        }
        Some(p) => {
            for (k, (base, size)) in p.pdram_pieces().into_iter().enumerate() {
                let name = PDRAM_PIECES
                    .get(k)
                    .ok_or_else(|| err("the one fabric: the MCU's own PDRAM falls in more than four pieces"))?;
                first.push(ram(name, base, size, ids.pdram, base - bf.pdram.base, true));
            }
            let (lo, hi) = p.big_mcu;
            let big = Window {
                base: lo,
                size: hi - lo,
                store: ids.pdram,
                offset: lo - bf.pdram.base,
                banks: p.big.clone(),
            };
            let (slo, shi) = p.small_mcu;
            let small = Window {
                base: slo,
                size: shi - slo,
                store: ids.dspwin,
                offset: 0,
                banks: p.small.clone(),
            };
            // the big banks' window executes when the ARM's fetch window can cover its geometry (the HLE map's PDRAM
            // executes); the small banks' does not (nor does the HLE map's DSP window)
            first.push(Region {
                exec_ok: big.size.is_power_of_two() && lo & (big.size - 1) == 0,
                dev: Some(id::DSP_BANKS_BIG),
                backing: Some(Backing {
                    store: big.store,
                    offset: big.offset,
                }),
                ..Region::new("pdram.banks", lo, big.size, kind::MMIO)
            });
            first.push(Region {
                dev: Some(id::DSP_BANKS_SMALL),
                backing: Some(Backing {
                    store: small.store,
                    offset: 0,
                }),
                ..Region::new("dsp-banks", slo, small.size, kind::MMIO)
            });
            fab.d.banks = lle::part(BankWindows::new(big, small, &p.map.bank_moves));
        }
    }
    let mut regions = first;
    // The UPP RAM chip select is open on boards with internal PDRAM only (for example NHM-7). Keep the store as a
    // zero-length arena member so existing StoreIds and state layouts remain stable, but do not expose a zero-sized
    // bus region: accesses to the absent chip must take the normal unmapped/open-bus path.
    if bf.sram.bytes != 0 {
        regions.push(ram("sram", bf.sram.base, bf.sram.bytes, ids.sram, 0, false));
    }
    regions.extend([
        mdi::region_of(&fab.d.mdi.layout, ids.mdi),
        ram("w-05100000", 0x0510_0000, 0x1000, ids.w51, 0, false),
        ram("w-07000000", 0x0700_0000, 0x2000, ids.w70, 0, false),
    ]);
    for r in regions {
        let name = r.name;
        fab.view
            .add(r, &fab.stores)
            .map_err(|e| err(format!("region '{name}' refused ({e:?})")))?;
    }
    {
        let mut devs = CpuDevs {
            d: &mut fab.d,
            brain: &mut fab.brain,
        };
        let mut bus = Bus {
            views: core::slice::from_mut(&mut fab.view),
            view: 0,
            stores: &mut fab.stores,
            devs: &mut devs,
            ctx: &mut fab.cx,
            obs: &mut fab.obs,
        };
        NorAttach::attach(&mut bus, |d: &mut CpuDevs<'_>| &mut d.d.nor)
            .map_err(|e| err(format!("NOR attach failed: {e:?}")))?;
    }
    fab.flash_region = fab
        .view
        .region_named("flash")
        .ok_or_else(|| err("the NOR's flash window is missing"))?;
    map_flash_copies(fab, bf)?;
    let wiring = fab.d.stwire.is_some();
    let lle = fab.d.lle.is_some();
    let mut sk = 0u16;
    for b in &BLOCKS {
        let (base, size, words) = (b.base, b.size, b.words);
        let name = if lle {
            crate::lle::block_name(base, b.name)
        } else {
            b.name
        };
        let dev = block_dev(b.answer, wiring, lle).unwrap_or_else(|| {
            let k = sk;
            sk += 1;
            DevId(id::SCRATCH0 + k)
        });
        let r = Region {
            widths: if words { widths::W16 | widths::W32 } else { widths::W16 },
            dev: Some(dev),
            ..Region::new(name, base, size, kind::MMIO)
        };
        fab.view
            .add(r, &fab.stores)
            .map_err(|e| err(format!("upp8m: block {name} at 0x{base:08X} refused ({e:?})")))?;
    }
    let r = Region {
        exec_ok: true,
        writable: false,
        backing: Some(Backing {
            store: ids.rom,
            offset: 0,
        }),
        ..Region::new("bootrom", bootrom::BASE, bootrom::SIZE, kind::ROM)
    };
    fab.view
        .add(r, &fab.stores)
        .map_err(|e| err(format!("the boot ROM refused ({e:?})")))?;
    if let Some(c) = fab.obs.probe.get_mut().and_then(Probe::coverage_mut) {
        c.set_blocks(crate::coverage::blocks(wiring, lle));
    }
    fab.place_vectors();
    Ok(())
}

/// The copies of a NOR die smaller than chip select 0's decode ([`crate::node::CS0_DECODE`]), in the flash window and
/// in its raw alias: the part has no address line above its size, so it answers in each copy of itself above it. Each
/// copy is an MMIO region over the die's store that dispatches to the die's device: a read answers as the die's mode
/// says (the array or its status), a write reaches its command machine, and a fetch takes the array, as in the window.
/// A die that fills the decode, as every 128 Mbit board's does, has none.
fn map_flash_copies(fab: &mut Fab, bf: &BoardFacts) -> Result<(), NodeRefusal> {
    let die = bf.flash_bytes;
    let windows = [(bf.flash_base, "flash-copy"), (bf.flash_raw_alias, "flash-raw-copy")];
    for (base, name) in windows {
        if base == 0 {
            continue;
        }
        let mut at = die;
        while at < crate::node::CS0_DECODE {
            let r = Region {
                exec_ok: true,
                writable: false,
                backing: Some(Backing {
                    store: fab.ids.nor,
                    offset: 0,
                }),
                dev: Some(id::NOR),
                ..Region::new(name, base + at, die, kind::MMIO)
            };
            fab.view
                .add(r, &fab.stores)
                .map_err(|e| err(format!("the NOR's copy at 0x{:08X} refused ({e:?})", base + at)))?;
            at += die;
        }
    }
    Ok(())
}

/// The one fabric's DSP side: the DSP's internal RAM (the last store), its views over the MCU's (each window resolved
/// to its backing), and the watches its code needs. The reset vector's page is IVPD after a hardware reset
/// (SPRU371F §5.5). `fast_return` is the die's ([`BoardFacts::dsp_fast_return`]).
pub(super) fn dsp_views(
    fab: &mut Fab,
    plan: &Plan,
    cfg: DspFabricConfig,
    fast_return: bool,
) -> Result<(), NodeRefusal> {
    let iram = fab
        .stores
        .add_zeroed("dsp-iram", words::byte_of(plan.map.iram_words) as usize);
    let reset_page = u32::from(Regs::hardware_reset(StatusLayout::Lead3).ivpd) << 8;
    let mut dsp = Lead3Instance::build(plan, cfg, &fab.view, &fab.stores, iram, fab.ids.dspwin, reset_page)
        .map_err(|r| NodeRefusal(r.0))?;
    dsp.fast_return = fast_return;
    dsp.watch(&mut fab.stores);
    // ARM code a device writes: the whole die (the MCU's writes reach the NOR's command machine, never its store)
    let nor = fab.ids.nor;
    let die = fab.stores.bytes(nor).len() as u32;
    fab.stores.watch(nor, 0, die);
    fab.dsp = lle::part(dsp);
    fab.code.ok = code_ok(fab);
    Ok(())
}

/// The MCU's code pages' reach (`CodeReach::ok`), by store. In LLE mode's one fabric every write reaches the core (the
/// core's own by address, the rest through the watch route, the fabric's `arm_code` or `Fab::code_wrote`) except the
/// API RAM's, which the HLE mailbox and the cursors write directly (`Stores::split_mut`, `bytes_mut`): its code is read
/// each time.
///
/// Nothing is kept for a view with a writable alias (a second address for the same bytes, which no code page names);
/// the UPP's map has none (the die's raw window is a device that writes only by program and erase, through the watch
/// route). Nor for a store that a plain writable region shows at another address than an executable one.
fn code_ok(fab: &Fab) -> Vec<bool> {
    let regions = fab.view.regions();
    let aliased = regions
        .iter()
        .any(|r| r.alias_delta != 0 && r.dev.is_none() && r.writable);
    if aliased {
        return Vec::new();
    }
    let mut ok: Vec<bool> = (0..fab.stores.len())
        .map(|i| StoreId(i as u16) != fab.ids.mdi)
        .collect();
    for w in regions.iter().filter(|r| r.writable && r.dev.is_none()) {
        let Some(wb) = w.backing else { continue };
        for x in regions.iter().filter(|r| r.exec_ok) {
            let Some(xb) = x.backing else { continue };
            let (wlo, xlo) = (u64::from(wb.offset), u64::from(xb.offset));
            let overlap = wlo < xlo + u64::from(x.size) && xlo < wlo + u64::from(w.size);
            let same_place = i64::from(w.base) - i64::from(wb.offset) == i64::from(x.base) - i64::from(xb.offset);
            if wb.store == xb.store
                && overlap
                && !same_place
                && let Some(o) = ok.get_mut(usize::from(wb.store.0))
            {
                *o = false;
            }
        }
    }
    ok
}

/// The board's levels, then `--adc`, the power key held (`--power-hold` other than 0), the restored RTC and the card
/// detect.
pub(super) fn board_levels(fab: &mut Fab, bf: &BoardFacts, o: &UppOptions, power_key_held: bool) {
    let levels = BoardLevels {
        adc: &bf.adc,
        vchar_in: bf.vchar_in,
        vchar_out: bf.vchar_out,
        ichar_on: bf.ichar_on,
        ichar_off: bf.ichar_off,
        detect_in: bf.detect_in,
        detect_out: bf.detect_out,
        hook_open: bf.hook_open,
        hook_up: bf.hook_up,
        hook_down: bf.hook_down,
    };
    fab.d.uem.apply_board(&mut fab.cx, &levels);
    // the thermometer at 25 °C from power-on: a start whose first reading is no temperature latches the phone's error
    // until the next start
    if let Some(t) = bf.thermometer {
        fab.d.uem.set_adc(t.supply_channel, t.ntc.supply_reading);
        fab.d
            .uem
            .set_adc(t.sense_channel, ngfxe_part_sensor::ntc::sense_reading(&t.ntc, 250));
    }
    for &(ch, v) in &o.adc {
        fab.d.uem.set_adc(ch, v);
    }
    fab.drain();
    if power_key_held {
        fab.d.uem.power_key_level(true);
    }
    if let Some(r) = &o.rtc {
        fab.d.uem.rtc_restore(fab.cx.now, r);
    }
    if fab.d.card.is_some() {
        fab.d.uem.sim_card_det = true;
    }
}

/// Whether the block for `answer` is a scratch block on this board (no device from `block_dev`).
pub(crate) fn is_scratch(answer: Answer, wiring: bool, lle: bool) -> bool {
    block_dev(answer, wiring, lle).is_none()
}

/// The block's device, `None` for a scratch block; in LLE mode also LLE mode's blocks (`crate::lle::lle_dev`).
fn block_dev(answer: Answer, wiring: bool, lle: bool) -> Option<DevId> {
    if lle && let Some(d) = crate::lle::lle_dev(answer, wiring) {
        return Some(d);
    }
    Some(match answer {
        Answer::Ctsi => id::CTSI,
        Answer::Accif => id::ACCIF,
        Answer::Uif => id::UIF,
        Answer::Pup => id::PUP,
        Answer::Testif if wiring => id::TESTIF,
        Answer::Simif => id::SIMIF,
        Answer::Brain => id::BRAIN,
        Answer::Sti => id::STI,
        Answer::Pll(k) => id::PLL[usize::from(k)],
        Answer::Ebusc => id::EBUSC,
        Answer::Lead3mmi => id::LEAD3MMI,
        Answer::Dspmif => id::DSPMIF,
        // LLE mode's alone, TESTIF without the wiring, and the blocks no mode models
        Answer::Rhea
        | Answer::Testif
        | Answer::Coder
        | Answer::Rxm
        | Answer::Scu
        | Answer::Mfi
        | Answer::Cdma
        | Answer::Scratch => return None,
    })
}
