// SPDX-License-Identifier: MPL-2.0

//! The models in build order: the stores and the fabric, the SoC's blocks and the companion ([`ChipA`], [`ChipB`]),
//! the board's parts, the DSP and the mixer ([`Parts`]), the NOR and the device set; LLE mode's RF front end.

use super::*;

/// The MCU's arena's least span: the MCU translator's (`ngfxe_xlat_arm::guest::ARENA`, 32 MiB) where it is built, so
/// that a board with a small NOR is translated as the others are: a 64 Mbit NOR with the RAMs lays out to 16 MiB,
/// which the translator refuses. Elsewhere the layout's own.
#[cfg(mcu_xlat)]
const MCU_ARENA: usize = ngfxe_xlat_arm::guest::ARENA;
/// See above.
#[cfg(not(mcu_xlat))]
const MCU_ARENA: usize = 1;

/// The stores, the models and the fabric, with the fold points and the UEM's power-on reset. Without a `die` the MCU
/// never runs ([`UppNode::made`]).
pub(super) fn fabric(
    bf: &BoardFacts,
    o: &UppOptions,
    die: Option<Box<[u8]>>,
    entry: u32,
    plan: Option<&Plan>,
    net: Box<dyn Network>,
) -> Result<Box<Fab>, NodeRefusal> {
    let mut cx = Ctx::new("ngfxe");
    let mut stores = Stores::new();
    // --- the stores ----------------------------------------------------------------------------------------------
    let pdram = stores.add_zeroed("pdram", bf.pdram.bytes as usize);
    // the one fabric: the small banks' whole run (the boot window at its top) in place of the 256-byte DSP window
    let dspwin = match plan {
        Some(p) => stores.add_zeroed("dsp-banks", p.small_bytes() as usize),
        None => stores.add_zeroed("dspwin", bf.dspwin.bytes as usize),
    };
    let sram = stores.add_zeroed("sram", bf.sram.bytes as usize);
    let mdi_store = mdi::store_of(&mdi_layout(bf, o)?, &mut stores);
    let w51 = stores.add_zeroed("w-05100000", 0x1000);
    let w70 = stores.add_zeroed("w-07000000", 0x2000);
    let nor_store = stores.add_zeroed("nor", bf.flash_bytes as usize);
    let mut rom = BootRom::for_node(o.bootrom_legacy, bf.boot_rom_thumb_return);
    if let Some(status) = bf.boot_rom_status {
        rom.set_status(status);
    }
    // the ROM's own time before the firmware's first instruction, where the board gives one: every reset starts there
    let time = bf.machine_hz * u64::from(bf.start_ms) / 1000;
    if time != 0 {
        rom.add_start(time, entry)
            .map_err(|e| err(format!("the boot ROM's time after a reset: {e:?}")))?;
    }
    let rom_store = stores.add("bootrom", Box::from(&rom.image()[..]));
    // one arena for the MCU's memories, owned by the NOR: the translator's soft TLB reaches each as an offset from one
    // base, and each store still saves on its own. PDRAM and the optional SRAM are zeroed, so nothing is copied (the
    // NOR's image comes at its attach). It spans the translator's span at least, which a small NOR's layout would not
    // (`MCU_ARENA`)
    if die.is_some() {
        stores
            .make_arena_zeroed_spanning(nor_store, &[pdram, sram], MCU_ARENA)
            .map_err(|e| err(format!("the MCU's arena: {e:?}")))?;
    }
    let ids = StoreIds {
        pdram,
        dspwin,
        sram,
        mdi: mdi_store,
        w51,
        w70,
        nor: nor_store,
        rom: rom_store,
    };
    let d = models(bf, o, die, net, &mut cx, &mut stores, ids)?;
    let mut brain = Brain::new(&wiring::brain());
    brain.bind_dma();
    brain.bind_dma_due();
    if bf.mcu_sound {
        brain.bind_ring();
    }
    // the probes, installed only when one is armed; the poll detector with --poll-k
    let probes = Probes::arm(&o.run.probes).map_err(|e| err(format!("{e}")))?;
    let mut obs = Observer::with_probe(probes);
    obs.poll.k = o.run.poll_k;
    let mut fab = Box::new(Fab {
        view: View::<Be32>::with_geometry(ViewId(0), AddrSpace::Data, crate::fabric::VIEW_GEOMETRY),
        stores,
        cx,
        d,
        brain,
        obs,
        // opened on the built node, after the NOR's probe write
        dr4t: None,
        st: StepCache::default(),
        run: RunnerPart::new(),
        power: Power::with_external_ram(bf.machine_hz, entry, bf.sram.bytes != 0),
        // bound to --signatures' landmarks, if any
        panic: Panic::from_landmarks(o.landmarks.as_ref()),
        rom,
        upp: UppCounters::default(),
        ids,
        flash_region: 0,
        pdram_base: bf.pdram.base,
        sw: Switches {
            irq_deliver: o.irq_deliver,
            quiet: o.run.quiet,
            watch_pc: o.run.watch_pc,
            rewind: false,
        },
        abort_source: "",
        lst1: None,
        // from SWI count 0
        swi: o.run.swi_log.then(|| SwiLog::new(0)),
        fetch: crate::fabric::FetchCache::NONE,
        code: crate::fabric::CodeReach::default(),
        ctsi_due_late: 0,
        device_phases: 0,
        quiet_ports: true,
        held_plain: true,
        quiet_accesses: 0,
        mcu_quiet: true,
        mcu_quiet_reads: 0,
        mcu_quiet_writes: 0,
        watch: crate::mcu_wait::Watch::default(),
        lead: crate::mcu_lead::LeadWatch::default(),
        dsp: None,
        tap: None,
        runs: crate::census::RunCensus::default(),
        qp: crate::phases::QuietPhases::default(),
        xlat_ilog: None,
        beside: None,
        split: false,
        away: false,
        cut: (u64::MAX, u64::MAX),
        flash_stale: false,
        second: None,
    });
    let (now, steps) = (fab.cx.now, fab.cx.steps);
    fab.obs.probe.set_clock(now, steps);
    for &f in &o.run.fold_at {
        fab.run
            .guard
            .at(f)
            .map_err(|_| err("--fold-at: a step given twice, or more than 16 steps"))?;
    }
    // the UEM's power-on reset, connected before it so "UEMINT low" reaches the fabric
    let f = &mut *fab;
    f.d.uem.reset(ResetKind::PowerOn, &mut f.cx);
    f.drain();
    Ok(fab)
}

/// The models, with the network `net` the radio camps on.
fn models(
    bf: &BoardFacts,
    o: &UppOptions,
    die: Option<Box<[u8]>>,
    net: Box<dyn Network>,
    cx: &mut Ctx,
    stores: &mut Stores,
    ids: StoreIds,
) -> Result<Box<Devs>, NodeRefusal> {
    let mut a = chip_a(bf, o, cx)?;
    let mut b = chip_b(bf, o, cx, &mut a.uem)?;
    let p = parts(bf, o, &mut a, &mut b, stores, ids.mdi, cx.now)?;
    let nor = nor(bf, o, die, stores, ids.nor)?;
    let osmo = o.osmo.then(|| Osmo::new(OSMO, !o.run.quiet));
    let mut d = devs(a, b, p, nor, osmo, ids.mdi, net);
    // the codec interface's other side, on a die whose main processor sends sound
    d.wave = bf.mcu_sound.then(|| Box::new(UifWave::new(bf.machine_hz)));
    // the loudspeaker amplifier the mix plays louder while it is on
    d.speaker_amp = bf.speaker_amp;
    // the radio in stereo: with the accessory line, on a board whose headset gets the receiver's left and right
    if d.accline.is_some() && d.tuner.is_some() && (bf.headset_amp.is_some() || d.uem.uemek().is_some()) {
        d.stereo = Some(crate::headset::Stereo::new(bf.headset_amp, &d.pup, &d.audio));
    }
    d.xbus = bf.xbus.map(|pins| Box::new(crate::xbus::Xbus::new(pins)));
    // the phone's sounds at their defaults, against which the mix plays the codec's sound
    d.volume = bf.volume.clone();
    // and its radio at the volume it starts with
    d.radio = bf.radio.clone();
    // LLE mode's blocks and the MDI's interrupt logic, over the API RAM as it stands (crate::lle)
    if o.dsp.runs_own_code() {
        let testif = d.stwire.is_none();
        let clocks = (d.ctsi.machine_hz, u64::from(d.ctsi.sys_hz));
        let rf = lle_rf(bf, &d.pup)?;
        // with the network on, the cell's air over it (crate::lle::air)
        let cell = d.net_on.then(|| {
            let layout = ngfxe_bts::Engine::layout(&*d.net);
            Box::new(crate::lle::air::CellAir::new(&layout, &o.air))
        });
        // the DMA's local port as the die's DSP maps it (`chip_a` refuses LLE mode without the DSP's facts)
        let dma_map = lle_fact(bf.dsp.as_deref())?.local_map;
        let tx_lead = lle_tx_lead(bf)?;
        let rx_delay = lle_rx_delay(bf, clocks)?;
        let ram = stores.bytes(ids.mdi);
        let layout = d.mdi.layout;
        // a build without LLE mode compiles these blocks out, the megacell's among them
        d.lle = Some(lle::build(|| {
            let mut dsp = crate::lle::LleDevs::new(
                LLE_DSP,
                ram,
                layout,
                testif,
                o.irq_deliver,
                clocks,
                tx_lead,
                rx_delay,
                rf,
                cell,
                dma_map,
            );
            dsp.codec.enabled = bf.codec_enabled_at_reset;
            if d.xbus.as_deref().is_some_and(crate::xbus::Xbus::has_voice) {
                let port = crate::lle::crates::megacell::pcm::PcmPort::new(LLE_DSP, clocks.0, TPS);
                dsp.voice = Some(Box::new(port));
            }
            Ok::<_, NodeRefusal>(dsp)
        })?);
    }
    Ok(d)
}

/// LLE mode's RF front end ([`crate::lle::rf`]): the board's RF die if fitted, as the model its part names
/// (`ngfxe_part_rf::RfDie::of`), its reset input, if the board draws one, at the line's present level, and the UEM's
/// DBUS target.
fn lle_rf(bf: &BoardFacts, pup: &Pup) -> Result<crate::lle::rf::LleRf, NodeRefusal> {
    let rf = lle_fact(bf.rf.as_ref())?;
    Ok(match rf {
        Some(r) => {
            let Some(mut d) = ngfxe_part_rf::RfDie::of(r.model, r.version) else {
                return Err(err(format!(
                    "--dsp lle: no model `{}` in this build for the RF die {}",
                    r.model, r.part
                )));
            };
            let reset = r.reset.map(|(line, high)| (u32::from(line), high));
            if let Some((line, high)) = reset {
                d.set_reset(pup.out(line) == high);
            }
            crate::lle::rf::LleRf::new(Some(d), reset)
        }
        None => crate::lle::rf::LleRf::new(None, None),
    })
}

/// The receive chain's delay in LLE mode, machine ticks on the CTSI's clocks `(machine_hz, sys_hz)`: the RF die's
/// quarter bits (`ngfxe_desc::RfPart::rx_delay`, a quarter bit 12 system clocks), else none. A delay longer than the
/// delay line holds is refused (`crate::lle::air::RxDelay::fits`).
fn lle_rx_delay(bf: &BoardFacts, clocks: (u64, u64)) -> Result<Option<u64>, NodeRefusal> {
    let rf = lle_fact(bf.rf.as_ref())?;
    let Some(qb) = rf.and_then(|r| r.rx_delay) else {
        return Ok(None);
    };
    let ticks = ngfxe_ip_upp::mfi::sample_period(clocks.0, clocks.1, 12) * u64::from(qb);
    let block = ngfxe_ip_upp::mfi::sample_period(clocks.0, clocks.1, ngfxe_ip_upp::mfi::SAMPLE_SYS_CLOCKS)
        * ngfxe_ip_upp::mfi::BLOCK_SAMPLES as u64;
    if !crate::lle::air::RxDelay::fits(ticks, block) {
        return Err(err(format!(
            "--dsp lle: the RF die's receive delay of {qb} quarter bits is longer than the receive delay line holds"
        )));
    }
    Ok(Some(ticks))
}

/// The MFI's transmit lead in LLE mode: the RF die's, else `ngfxe_ip_upp::mfi::tx::FIRST_SAMPLE`.
fn lle_tx_lead(bf: &BoardFacts) -> Result<u64, NodeRefusal> {
    let rf = lle_fact(bf.rf.as_ref())?;
    Ok(rf
        .and_then(|r| r.tx_lead)
        .map_or(ngfxe_ip_upp::mfi::tx::FIRST_SAMPLE, u64::from))
}

/// The CTSI, the PLLs, the CBUS master's event, the companion and its watchdog event.
fn chip_a(bf: &BoardFacts, o: &UppOptions, cx: &mut Ctx) -> Result<Box<ChipA>, NodeRefusal> {
    let hz = bf.machine_hz;
    let mut ctsi_config = wiring::ctsi(hz);
    ctsi_config.timer_start_on_reload = bf.timer_start_on_reload;
    let ctsi = Ctsi::build(&ctsi_config, cx.now).map_err(|_| err("the CTSI's clock divider is zero"))?;
    let pll_params = wiring::plls(PLL_SETTLE_TICKS);
    // LLE mode: each PLL with its DSP side, the DSP domain's rate from the die's formula at DSPPLL's lock
    // (`ngfxe_ip_upp::pll::Pll::dsp_domain`)
    let lle_pll = if o.dsp.runs_own_code() {
        let map = lle_fact(bf.dsp.as_deref())?;
        Some(PllLleConfig {
            dsp: LLE_DSP,
            ref_hz: map.pll_ref_hz,
        })
    } else {
        None
    };
    let one = |p: &PllConfig| match &lle_pll {
        Some(l) => Pll::with_lle(p, l),
        None => Pll::new(p),
    };
    let pll = [
        one(&pll_params[0]).map_err(|_| err("a PLL settles in zero ticks"))?,
        one(&pll_params[1]).map_err(|_| err("a PLL settles in zero ticks"))?,
        one(&pll_params[2]).map_err(|_| err("a PLL settles in zero ticks"))?,
    ];
    Cbus::register(&mut cx.sched, wiring::CB_CBUS).map_err(sched_err)?;
    let mut uem = Uem::new(bf.uem_backend, hz).map_err(|e| err(format!("the UEM: {e:?}")))?;
    cx.sched.register(wiring::CB_UEM_WDOG, "uem-wdog").map_err(sched_err)?;
    uem.bind_timer(wiring::CB_UEM_WDOG, 0);
    uem.set_destructive(o.run.wdt_strict);
    uem.connect_int(wiring::UEM_INT);
    uem.set_light_by_level(bf.light_by_level);
    uem.set_klight_by_level(bf.klight_by_level);
    uem.set_fm_by_mic3(bf.fm_by_mic3);
    Ok(Box::new(ChipA { ctsi, pll, uem }))
}

/// The [`ChipB`] blocks, SIMIF's event and the UEM's backup status the self-test wiring implies. LLE mode gives the
/// blocks the DSP reaches their DSP sides (`with_lle`) and models some scratch blocks (`crate::lle`).
fn chip_b(bf: &BoardFacts, o: &UppOptions, cx: &mut Ctx, uem: &mut Uem) -> Result<Box<ChipB>, NodeRefusal> {
    let hz = bf.machine_hz;
    let lle = o.dsp.runs_own_code();
    let mut uif = Uif::new(&wiring::uif(hz, bf.cbus_hz)).map_err(|e| err(format!("the UIF: {e:?}")))?;
    let mut pup = Pup::new();
    pup.wire_lines(wiring::GENIO_LINES);
    pup.wire_mbus(wiring::MBUS);
    // keys off the matrix: a released pin key holds its pin high; a port line key attaches the UIF's held lines (a
    // section only such boards register)
    let mut port_keys = [0u8; 2];
    for (_, line) in &bf.keys {
        match *line {
            KeyLine::Pin { pin } => pup.set_input(u32::from(pin), true, true),
            KeyLine::Line { port, bit } => {
                uif.attach_lines();
                port_keys[usize::from(port)] |= 1 << bit;
            }
            _ => {}
        }
    }
    if let Some(x) = bf.xbus {
        // the far end's request high and its wake line high, which latches its rise as a key's line does
        pup.set_input(u32::from(x.cts), true, true);
        uif.attach_lines();
        port_keys[usize::from(x.wake_in.0)] |= 1 << x.wake_in.1;
    }
    // port line keys, on those lines alone: a set IER bit latches the line's rise, and the keyboard's acknowledge
    // clears that latch with the matrix's [C:run: 06.22 on the 3220: the keypad handler (`0x0120277A`) sets a line
    // key's IER bit after the press (Left `P1IER` <- 0x0020, Right `P0IER` <- 0x0001), clears it after the release
    // (0x2000), restores the masks on every pass (`0x01202858`: `P0IMR` 0x0100/0x0001, `P1IMR` 0x3F00/0x003F) and
    // never touches ISR. Without the latch Right's release is missed; with the acknowledge clearing lines 0–4 alone,
    // Left's latch re-raises the interrupt at every restore]
    if port_keys != [0; 2] {
        uif.latch_rises_on_ier(port_keys);
        uif.set_ack_lines([
            ngfxe_ip_upp::uif::KBD_ACK_LINES | port_keys[0],
            ngfxe_ip_upp::uif::KBD_ACK_LINES | port_keys[1],
        ]);
    }
    let mut stwire = bf.wiring.clone().map(StWire::new);
    if lle && let Some(w) = stwire.as_mut() {
        w.testif.lle = lle::part(TestIfLle::new(LLE_DSP));
    }
    if stwire.is_some() {
        uem.status_set = bf.backup_status.0;
        uem.status_clear = bf.backup_status.1;
    }
    let simif = Simif::new(&wiring::simif(hz)).map_err(|_| err("the SIM UART's clock is zero"))?;
    Simif::register(&mut cx.sched, wiring::CB_SIMIF).map_err(sched_err)?;
    let wiring = stwire.is_some();
    let scratch: Vec<Scratch> = BLOCKS
        .iter()
        .filter(|b| is_scratch(b.answer, wiring, lle))
        .map(|b| Scratch::new(b.name, b.base, b.size.min(scratch::SCRATCH_MAX as u32)))
        .collect();
    let mif = DspMifConfig { asic_id: bf.asic_id };
    let accif = {
        let cfg = wiring::accif(hz);
        let mut a = if lle {
            Accif::with_lle(&cfg, LLE_DSP)
        } else {
            Accif::new(&cfg)
        };
        if bf.xbus.is_some() {
            a.wire_lport();
        }
        a
    };
    Ok(Box::new(ChipB {
        uif,
        pup,
        stwire,
        simif,
        resetpath: if lle {
            ResetPath::with_lle(LLE_DSP)
        } else {
            ResetPath::new()
        },
        accif,
        ebusc: Ebusc::new(),
        mmi: if lle {
            Lead3Mmi::with_lle(LLE_DSP)
        } else {
            Lead3Mmi::new()
        },
        // R1's write rule: a plain store [S]; the paired-bit rule is commentary only
        dspmif: if lle {
            DspMif::with_lle(
                &mif,
                &DspMifLleConfig {
                    dsp: LLE_DSP,
                    r1_rule: R1Rule::Plain,
                },
            )
        } else {
            DspMif::new(&mif)
        },
        scratch,
    }))
}

/// The board's parts, the MDI window, the DSP slot, the microphone, the mixer and the outputs.
fn parts(
    bf: &BoardFacts,
    o: &UppOptions,
    a: &mut ChipA,
    b: &mut ChipB,
    stores: &mut Stores,
    mdi_store: StoreId,
    now: u64,
) -> Result<Box<Parts>, NodeRefusal> {
    let hz = bf.machine_hz;
    let lcd = panel(bf, o)?;
    let cam = camera(bf, o)?;
    if cam.is_some() {
        b.uif.attach_cam();
    }
    let wires = Wires {
        lcd_reset: lcd.as_ref().and(bf.lcd).map(|l| u32::from(l.reset_genio)),
        cam_ce: cam.as_ref().map(|_| bf.camera.map_or(0, |c| u32::from(c.ce_genio))),
        ir_sd: bf.ir.map(|i| (u32::from(i.sd_genio), i.sd_active_high)),
        cover: o.cover.and(bf.cover),
    };
    let cover = fun_shell(bf, o, &mut b.pup)?;
    let accline = identified(bf, o, &b.pup, &a.uem)?;
    let magic = compass(bf)?;
    let gauge = gauge(bf)?;
    // the FM tuner on its GenIO pins, as the PUP's latch stands at power-on
    let tuner = bf.fm.map(|f| TunerPins::new(f, &mut b.pup));
    match bf.ir {
        Some(i) => b.accif.ir_power(b.pup.out(u32::from(i.sd_genio)) != i.sd_active_high),
        None => b.accif.ir_power(false),
    }
    let card = o.sim.card().map_err(err)?;
    b.simif.attach_card(card.is_some());
    let battery = match (o.battery_permille, bf.battery) {
        (Some(p), Some(pack)) => Some(Battery::new(
            &BatteryConfig {
                capacity_mah: pack.capacity_mah,
                soc_permille: p,
                r_int_mohm: pack.r_int_mohm,
                load_ma: bf.draw_ma,
            },
            hz,
            now,
        )),
        (Some(_), None) => return Err(err("--battery: this board names no pack")),
        (None, _) => None,
    };
    let bwire = BatteryWire::new(bf.ichar_on, bf.draw_ma);

    // --- the DSP, the MDI -----------------------------------------------------------------------------------------
    let mdi_win = MdiWin::new(&wiring::mdi(o.irq_deliver).with_layout(mdi_layout(bf, o)?));
    mdi_win.reset_cursors(stores.bytes_mut(mdi_store));
    let mut dsp = HleDsp::new(hz);
    dsp.set_log(o.dsp_log);
    dsp.attach_sleep(Some(a.ctsi.edge_ratio()));
    let mut mic = Mic::default();
    if let Some((pcm, rate)) = &o.mic {
        mic.load(pcm, *rate).map_err(|_| err("--mic: not a mono 16-bit PCM"))?;
    }
    // --- the mixer: the buzzer's source first (outputs), then the DSP's --------------------------------------------
    let mut audio = mixer(hz)?;
    let mut outputs = Outputs::new(
        Some(&mut *audio),
        LightWiring {
            display: bf.lights_display,
            keypad: bf.lights_keypad,
        },
        bf.cbus_hz,
        u32::try_from(hz).unwrap_or(u32::MAX),
        o.run.quiet,
    );
    if let Some(rows) = &bf.lights {
        outputs.set_lights_list(rows.to_vec());
    }
    if let Some(b) = &bf.buzzer {
        outputs.set_buzzer_part(b, &mut audio);
    }
    let tones = audio.source("dsp");
    let midi = audio.source("dsp-midi");
    debug_assert_eq!(tones, Some(DSP_SOURCE));
    debug_assert_eq!(midi, Some(MIDI_SOURCE));
    dsp.attach_audio(tones.zip(midi).map(|(t, m)| (t.0, m.0)));
    let dsp = match &o.dsp {
        DspSetup::Hle => DspSlot::Hle(dsp),
        DspSetup::Null => DspSlot::Null(NullDsp),
        DspSetup::Replay(script) => DspSlot::Replay(Box::new(ReplayDsp::new(script))),
        DspSetup::Lle => DspSlot::Lle,
        // wired as the HLE is; a build without LLE mode refuses `--dsp shadow` before any node is built
        DspSetup::Shadow => DspSlot::Shadow(lle::build(|| {
            Ok::<_, NodeRefusal>(crate::lle::shadow::ShadowSlot::new(hz, a.ctsi.edge_ratio()))
        })?),
    };
    Ok(Box::new(Parts {
        lcd,
        cam,
        wires,
        cover,
        accline,
        magic,
        gauge,
        tuner,
        card,
        battery,
        bwire,
        mdi: mdi_win,
        dsp,
        mic,
        mic_default: o.mic_sample,
        audio,
        outputs,
    }))
}

/// The functional cover `--fit cover=fun-shell` fits, clipped on when the phone is made, its lines driven into the PUP
/// as at power-on (supply off: SCL and SDA low, FCINT held low by the cover). Without the option, none, and the PUP
/// untouched.
///
/// # Errors
///
/// The option on a board without the cover's contacts.
#[inline(never)]
fn fun_shell(bf: &BoardFacts, o: &UppOptions, pup: &mut Pup) -> Result<Option<Box<Cover>>, NodeRefusal> {
    let Some(accessory) = o.cover else {
        return Ok(None);
    };
    let Some(shell) = ngfxe_part_input::Shell::of(accessory) else {
        return Err(err(alloc::format!("--fit cover={accessory}: no model of that shell")));
    };
    let Some(p) = bf.cover else {
        return Err(err(
            "--fit cover=fun-shell: this board has no functional cover's contacts",
        ));
    };
    let mut c = Cover::new(true).with_shell(shell);
    if let Some(s) = &o.cover_suite {
        let suite = ngfxe_part_input::cover::push::Suite::new(s.folder, s.jad_type, s.jar_type, &s.jad, &s.jar)
            .map_err(|why| err(alloc::format!("--cover-suite: {why}")))?;
        c = c.with_suite(suite);
    }
    let (scl, sda, int, vout) = p.pins();
    let l = c.lines(
        ngfxe_part_input::Pins {
            scl: pup.driven(scl),
            sda: pup.driven(sda),
            fcint: pup.driven(int),
            vout: pup.driven(vout) == Some(true),
        },
        0,
    );
    pup.set_input(scl, true, l.scl);
    pup.set_input(sda, true, l.sda);
    pup.set_input(int, true, l.fcint);
    Ok(Some(Box::new(c)))
}

/// The identified accessory `--fit pop-port=ACCESSORY` fits at the Pop-Port ([`crate::accline`]), its supply as the
/// phone's switch stands at power-on. Without the option, none, and the PUP, the line's readings and the sections
/// untouched.
///
/// # Errors
///
/// The option on a board with no Pop-Port whose accessory supply is switched.
#[inline(never)]
fn identified(
    bf: &BoardFacts,
    o: &UppOptions,
    pup: &Pup,
    uem: &Uem,
) -> Result<Option<Box<crate::accline::AccLineFit>>, NodeRefusal> {
    use crate::accline::AccLineFit;
    let Some(fit) = o.accessory else {
        return Ok(None);
    };
    let Some(p) = bf.pop_port else {
        return Err(err(alloc::format!(
            "--fit pop-port={}: this board has no Pop-Port whose accessory supply is switched",
            fit.id
        )));
    };
    let mut a = AccLineFit::new(fit, p.vout, bf.detect_out, wiring::ACCLINE_FIQ);
    a.supply(p.vout.on(pup, uem), 0);
    Ok(Some(Box::new(a)))
}

/// The compass the board fits (its converter on the CBUS), or none.
///
/// # Errors
///
/// A part whose model is not `ngfxe-part-sensor`'s MagIC.
#[inline(never)]
fn compass(bf: &BoardFacts) -> Result<Option<Box<ngfxe_part_sensor::Magic>>, NodeRefusal> {
    let Some(c) = bf.compass else {
        return Ok(None);
    };
    if c.model != ngfxe_part_sensor::MODEL_KEY {
        return Err(err(format!(
            "the compass {}: no model for its key {:?} in this build",
            c.part, c.model
        )));
    }
    Ok(Some(Box::new(ngfxe_part_sensor::Magic::new(
        ngfxe_part_sensor::MagicConfig {
            device: c.device,
            id: c.id,
            counts_per_mgauss: c.counts_per_mgauss,
            ticks_per_second: ngfxe_ip_upp::clock::SYSCLK_HZ,
        },
    ))))
}

/// The current gauge the board fits, or none. Its interrupt is not wired on any UPP board: the software polls it.
///
/// # Errors
///
/// A part whose model is not `ngfxe-part-power`'s ZOCUS.
#[inline(never)]
fn gauge(bf: &BoardFacts) -> Result<Option<Box<Zocus>>, NodeRefusal> {
    let Some(g) = bf.gauge else {
        return Ok(None);
    };
    if g.model != ngfxe_part_power::zocus::MODEL_KEY {
        return Err(err(format!(
            "the current gauge {}: no model for its key {:?} in this build",
            g.part, g.model
        )));
    }
    Ok(Some(Box::new(Zocus::build(&ZocusConfig {
        device: g.device,
        id: g.id,
        interrupt: false,
    }))))
}

/// The DSP program's MDI layout (`UppOptions::mailbox`), checked, or the first layout. The HLE writes the first
/// layout's cells itself (its frame counter at `+0x650`), alone or shadowing the Lead3, so it would write into
/// another layout's rings.
///
/// # Errors
///
/// A layout that does not close (`ngfxe_mdi::Layout::of`); the HLE under another layout.
pub(super) fn mdi_layout(bf: &BoardFacts, o: &UppOptions) -> Result<ngfxe_mdi::Layout, NodeRefusal> {
    let mut layout = ngfxe_mdi::Layout::RINGS_250_250;
    if let Some(f) = o.mailbox.as_ref() {
        layout = ngfxe_mdi::Layout::of(f.m2d_slots, f.d2m_slots, f.cursors, f.frame_counter, f.window)
            .map_err(|why| err(format!("the DSP program's MDI layout: {why}")))?;
    }
    if layout != ngfxe_mdi::Layout::RINGS_250_250 && matches!(o.dsp, DspSetup::Hle | DspSetup::Shadow) {
        return Err(err(format!(
            "the DSP program lays out the MDI with a d2m ring of {} (its cursors at +0x{:03X}): the stand-in knows the \
             first layout alone, whose frame counter lies inside that ring -- run the DSP's own code (--dsp lle)",
            layout.d2m_slots,
            layout.cursors - ngfxe_mdi::WIN_BASE
        )));
    }
    if let Some(bytes) = bf.api_ram_bytes {
        if bytes > ngfxe_mdi::MAX_API_BYTES {
            return Err(err("the board's API RAM is larger than the supported MDI aperture"));
        }
        layout.api_bytes = layout.api_bytes.max(bytes);
    }
    Ok(layout)
}

/// The panel the board names first, or `--lcd`'s, or none.
fn panel(bf: &BoardFacts, o: &UppOptions) -> Result<Option<Lcd>, NodeRefusal> {
    let name: Option<&str> = match &o.panel {
        PanelChoice::Board => bf.panels.first().copied(),
        PanelChoice::Named(n) => Some(n.as_str()),
        PanelChoice::None => None,
    };
    let Some(n) = name else {
        return Ok(None);
    };
    let Some(link) = &bf.lcd else {
        return Err(err(format!(
            "no display is on this node of the board, so panel '{n}' has no link"
        )));
    };
    let pd = panel_by_name(n).ok_or_else(|| err(format!("no panel named '{n}'")))?;
    Lcd::new(pd, &link.view)
        .map(Some)
        .map_err(|e| err(format!("panel init failed: {e:?}")))
}

/// The camera accelerator the board names, with `--camera`'s scene.
fn camera(bf: &BoardFacts, o: &UppOptions) -> Result<Option<CamHwa>, NodeRefusal> {
    match (&bf.camera, &o.camera) {
        (Some(c), choice) if !matches!(choice, CameraChoice::None) => {
            let part = cam_part(c.hwa).ok_or_else(|| {
                err(format!(
                    "board {} names camera part '{}', which the camera model does not know",
                    bf.board_id, c.hwa
                ))
            })?;
            let scene = match choice {
                CameraChoice::Scene(s, _) => s.clone(),
                _ => Scene::Pattern,
            };
            let cfg = CamConfig {
                part: *part,
                sensor_w: c.sensor_w,
                sensor_h: c.sensor_h,
                machine_hz: u32::try_from(bf.machine_hz).unwrap_or(u32::MAX),
            };
            CamHwa::new(&cfg, scene)
                .map(Some)
                .map_err(|e| err(format!("camera init failed: {e:?}")))
        }
        (None, CameraChoice::Scene(..)) => Err(err(format!("board {} has no camera for --camera", bf.board_id))),
        _ => Ok(None),
    }
}

/// The mixer.
fn mixer(hz: u64) -> Result<Box<Audio>, NodeRefusal> {
    match Audio::new(u32::try_from(hz).unwrap_or(u32::MAX)) {
        Ok(a) => Ok(Box::new(a)),
        Err(e) => Err(err(format!("audio: {e:?}"))),
    }
}

/// The NOR die with the laid image, attached over its store but not mapped; erased without one.
fn nor(
    bf: &BoardFacts,
    o: &UppOptions,
    die: Option<Box<[u8]>>,
    stores: &mut Stores,
    nor_store: StoreId,
) -> Result<NorAttach, NodeRefusal> {
    let mut ncfg = NorConfig {
        name: "nor",
        geom: bf.nor_geometry,
        jedec: o.flash_id.unwrap_or(bf.nor_jedec),
        master_per_tick: TPS,
        ..NorConfig::default()
    };
    ncfg.set_ticks(NorTiming::ticks(
        (!o.nor_instant).then_some(&bf.nor_timing),
        bf.machine_hz,
    ));
    let acfg = NorAttachConfig {
        nor: ncfg,
        cmdset_explicit: false,
        base: bf.flash_base,
        size: bf.flash_bytes,
        alias_base: bf.flash_raw_alias,
        exec_ok: true,
        widths: 0,
        region_name: Some("flash"),
        alias_name: Some("flash-raw-alias"),
        ws_async: [[0; 2]; 2],
        ws_burst: [[0; 2]; 2],
        burst_at_reset: false,
        image_bytes: bf.flash_bytes as usize,
    };
    if let Some(die) = &die
        && die.len() != bf.flash_bytes as usize
    {
        return Err(err(format!(
            "the die is {} bytes; board {}'s NOR is {}",
            die.len(),
            bf.board_id,
            bf.flash_bytes
        )));
    }
    NorAttach::new(acfg, die, stores, nor_store, id::NOR).map_err(|e| err(format!("NOR attach failed: {e:?}")))
}

/// The models, each moved out of its box into one.
fn devs(
    a: Box<ChipA>,
    b: Box<ChipB>,
    p: Box<Parts>,
    nor: NorAttach,
    osmo: Option<Osmo>,
    mdi_store: StoreId,
    net: Box<dyn Network>,
) -> Box<Devs> {
    Box::new(Devs {
        ctsi: a.ctsi,
        pll: a.pll,
        uif: b.uif,
        pup: b.pup,
        stwire: b.stwire,
        simif: b.simif,
        resetpath: b.resetpath,
        accif: b.accif,
        ebusc: b.ebusc,
        mmi: b.mmi,
        dspmif: b.dspmif,
        scratch: b.scratch,
        nor,
        osmo,
        uem: a.uem,
        lcd: p.lcd,
        cam: p.cam,
        cover: p.cover,
        accline: p.accline,
        magic: p.magic,
        gauge: p.gauge,
        tuner: p.tuner,
        card: p.card,
        battery: p.battery,
        bwire: p.bwire,
        dsp: p.dsp,
        mdi: p.mdi,
        mdi_store,
        net_on: net.on_air(),
        net,
        audio: p.audio,
        stereo: None,
        outputs: p.outputs,
        mic: p.mic,
        mic_default: p.mic_default,
        sounds: ngfxe_emu_core::surface::SoundStore::default(),
        wires: p.wires,
        lines: Vec::new(),
        inject: None,
        rhea: None,
        banks: None,
        lle: None,
        wave: None,
        speaker_amp: None,
        xbus: None,
        volume: Box::default(),
        radio: Box::default(),
    })
}
