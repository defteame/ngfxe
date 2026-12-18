// SPDX-License-Identifier: MPL-2.0

//! The node's run lines and end-of-run reports, as data the session orders among its own lines (the machine's `entry`
//! and `nor` lines are the assembly's). Lines come without their newline; `--quiet` is the caller's.
//!
//! The lines are recorded text. The boot-progress checks parse `upp8m:` and `untouched:`, `dsp-l1: arms= replies=`,
//! `MDI sent= … posted= taken=`, the boot ROM's `calls=` and the census's rows.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use ngfxe_emu_instruments::coverage::Coverage;
use ngfxe_emu_instruments::probe::{Probe, ProbeReport, WatchPcReport};

use crate::board::{BoardFacts, MemoryPackage};
use crate::fabric::By;
use crate::node::UppNode;
use crate::outputs::OutputsReport;

fn split(text: &str) -> Vec<String> {
    text.lines().map(String::from).collect()
}

/// What `write` writes, as lines (a `String` refuses no write).
fn lines(write: impl FnOnce(&mut String) -> fmt::Result) -> Vec<String> {
    let mut text = String::new();
    let _ = write(&mut text);
    split(&text)
}

/// `v` with one decimal (`%.1f`), as the recorded lines print it.
fn f1(v: f64) -> String {
    format!("{v:.1}")
}

impl UppNode {
    /// The SoC's report: each block's report, then the scratch census and, in LLE mode, the RHEA latch.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_chipset_report(&self, mut f: &mut dyn Write) -> fmt::Result {
        let d = &self.fab.d;
        d.ctsi.report(f)?;
        d.ctsi.report_lle(f)?;
        d.uem.report(f)?;
        d.uif.cbus.report(&mut f)?;
        let lcd = d.lcd.as_ref().map(|l| l.panel().name);
        let cam = d.cam.as_ref().map(|c| c.part().id);
        d.uif.report(&mut f, lcd, cam)?;
        if let Some(w) = &d.wave {
            w.report(f)?;
        }
        d.accif.report(&mut f)?;
        d.pup.report(&mut f)?;
        if let Some(c) = &d.cover {
            c.report(&mut f)?;
        }
        if let Some(a) = &d.accline {
            a.report(f)?;
        }
        if let Some(w) = &d.stwire {
            w.report(f)?;
        }
        if let Some(t) = &d.tuner {
            t.report(f)?;
        }
        d.simif.report(&mut f)?;
        self.fab.brain.report(&mut f)?;
        d.ebusc.report(&mut f)?;
        d.mmi.report(&mut f)?;
        d.dspmif.report(&mut f)?;
        self.write_scratch_census(f)?;
        match d.rhea.as_deref() {
            Some(r) => r.write_report(f),
            None => Ok(()),
        }
    }

    /// The scratch census: the header, a row per touched block, the untouched ones named.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_scratch_census(&self, f: &mut dyn Write) -> fmt::Result {
        crate::scratch::write_census(f, crate::scratch::UPP_BLOCKS, &self.fab.d.scratch)
    }

    /// The DSP's report: the HLE's (led by `dsp-l1: arms= replies= …`), LLE mode's ([`UppNode::write_lle_report`]), or
    /// one line naming what the slot holds instead.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_dsp_report(&self, mut f: &mut dyn Write) -> fmt::Result {
        match &self.fab.d.dsp {
            crate::slot::DspSlot::Hle(h) => h.report(&mut f),
            crate::slot::DspSlot::Null(_) => writeln!(f, "dsp       nothing behind the MDI (--dsp null)"),
            crate::slot::DspSlot::Replay(r) => {
                let s = &r.stats;
                writeln!(
                    f,
                    "dsp       replay: {} m2d record(s) taken ({} unlike the script's), {} d2m posted, {} wait(s), {} \
                     left",
                    s.taken,
                    s.mismatched,
                    s.posted,
                    s.waits,
                    r.remaining()
                )
            }
            crate::slot::DspSlot::Lle => self.write_lle_report(f),
            // LLE mode's lines, then the predictor's and the comparator's
            crate::slot::DspSlot::Shadow(s) => {
                self.write_lle_report(f)?;
                s.write_report(self.fab.cx.now, f)
            }
        }
    }

    // --- the probes and the outputs ---------------------------------------------------------------------

    /// The probes' end-of-run tables, `top` rows each (`--report-top`), not under `--quiet`; `None` when no probe is
    /// armed.
    #[must_use]
    pub fn probe_report(&self, top: u32) -> Option<ProbeReport> {
        self.fab.obs.probe.get().map(|p| p.report(top))
    }

    /// The coverage table (`--coverage`, `--coverage-out`); `None` unless asked for.
    #[must_use]
    pub(crate) fn coverage_table(&self) -> Option<&Coverage> {
        self.fab.obs.probe.get().and_then(Probe::coverage)
    }

    /// `--watch-pc`'s end-of-run lines, not under `--quiet`; `None` without `--watch-pc`.
    #[must_use]
    pub(crate) fn watch_pc_report(&self) -> Option<WatchPcReport> {
        let f = &self.fab;
        (f.sw.watch_pc != 0).then(|| WatchPcReport {
            pc: f.sw.watch_pc,
            hit: f.run.watch_hit.then_some((f.run.watch_at, f.run.watch_regs)),
        })
    }

    /// The outputs' end-of-run report, after the last [`UppNode::outputs_tick`] and [`UppNode::audio_render`]; not
    /// under `--quiet`.
    pub fn outputs_report(&mut self) -> OutputsReport {
        let now = self.fab.cx.now;
        self.fab.d.outputs.report(now)
    }

    /// The mixer's end-of-run lines.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_audio_report(&self, mut f: &mut dyn Write) -> fmt::Result {
        self.fab.d.audio.report(&mut f)
    }
}

/// The run's lines.
impl UppNode {
    /// `board`, `memory`, `silicon`, `companion`, `panel`, and where fitted `camera`, `cover` and `accessory`. `jedec`:
    /// the JEDEC triple the die answers, as `--flash-id` stores it; `package`: the package the NOR and the external RAM
    /// share; `flash_id_given`: `--flash-id` replaced the board's; `scene`: `pattern` or the `--camera` file.
    #[must_use]
    pub(crate) fn board_lines(
        &self,
        facts: &BoardFacts,
        package: Option<&MemoryPackage>,
        jedec: (u32, u32, u32),
        flash_id_given: bool,
        scene: &str,
    ) -> Vec<String> {
        let f = facts;
        let d = &self.fab.d;
        let mut out = Vec::new();
        out.push(format!(
            "board     {} -- {}; self-test wiring {}",
            f.board_id,
            f.board_title,
            if f.wiring.is_some() {
                "fitted"
            } else {
                "NONE (TESTIF stays scratch)"
            }
        ));
        let mut mem = if f.sram.bytes == 0 {
            format!(
                "memory    NOR {} MiB answering {:04X}/{:04X}/{:04X}{}; no external RAM",
                f.flash_bytes >> 20,
                jedec.0,
                jedec.1,
                jedec.2,
                if flash_id_given { " (--flash-id)" } else { "" },
            )
        } else {
            format!(
                "memory    NOR {} MiB answering {:04X}/{:04X}/{:04X}{}; {} {} KiB at 0x{:08X}, window 0x{:08X} bytes",
                f.flash_bytes >> 20,
                jedec.0,
                jedec.1,
                jedec.2,
                if flash_id_given { " (--flash-id)" } else { "" },
                if f.sram_kind == 1 { "UtRAM" } else { "SRAM" },
                f.sram_device_bytes >> 10,
                f.sram.base,
                f.sram.bytes
            )
        };
        if let Some(p) = package {
            let _ = write!(
                mem,
                "; {} {} {}{}{}",
                p.refdes,
                p.code,
                p.desc,
                if p.die.is_some() { " = " } else { "" },
                p.die.unwrap_or("")
            );
        }
        out.push(mem);
        out.push(format!(
            "silicon   {} -- {}; asic id 0x{:04X}",
            f.silicon_id, f.silicon_title, f.asic_id
        ));
        out.push(format!(
            "companion {} -- {}; register model {}",
            f.companion_id,
            f.companion_title,
            f.uem_backend.name()
        ));
        out.push(format!(
            "panel     {} on the UIF 9-bit link, reset = GenIO {}",
            d.lcd.as_ref().map_or("NONE", |l| l.panel().name),
            f.lcd_reset_genio
        ));
        if let (Some(cam), Some(cf)) = (d.cam.as_ref(), f.camera.as_ref()) {
            out.push(format!(
                "camera    {} on the UIF camera port, sensor {}x{}, CE = GenIO {}; scene {scene}",
                cam.part().id,
                cf.sensor_w,
                cf.sensor_h,
                cf.ce_genio
            ));
        }
        if let (Some(c), Some(p)) = (d.cover.as_ref(), f.cover) {
            out.push(format!(
                "cover     {} at the functional cover's contacts: SCL = GenIO {}, SDA = GenIO {}, INT = GenIO {}, VOUT \
                 = GenIO {}; its presence, its link and its push",
                c.shell().name(),
                p.scl,
                p.sda,
                p.int,
                p.vout
            ));
        }
        if let Some(a) = d.accline.as_deref() {
            let fit = a.fit();
            let vout = match a.vout() {
                crate::accline::Vout::Pin(pin) => format!("GenIO {pin}"),
                crate::accline::Vout::Uemek => String::from("the UEMEK's device 2 register 0x19 bit 7"),
            };
            let what = if fit.is_empty() {
                String::from("none yet (an identified accessory can be plugged in while the phone runs)")
            } else {
                format!("{} ({}.{} v{})", fit.id, fit.class, fit.ty, fit.version)
            };
            out.push(format!(
                "accessory {what} at the Pop-Port: its line on ADC channel {}, its supply switched by {vout}; the \
                 accessory line's engine at PUP +0x34",
                crate::accline::LINE_CHANNEL
            ));
        }
        out
    }

    /// `battery`: the cell `--battery` put behind the UEM, or VBAT pinned at the board's (or `--adc`'s) reading.
    #[must_use]
    pub(crate) fn battery_line(&self, facts: &BoardFacts) -> String {
        let d = &self.fab.d;
        match (d.battery.as_ref(), facts.battery.as_ref()) {
            (Some(cell), Some(pack)) => format!(
                "battery   {} {} mAh Li-ion cell at {}% (OCV {} mV), charged at {} mA by the charger, {} mA drawn while \
                 on [S model: ngfxe-part-power]",
                pack.name,
                pack.capacity_mah,
                f1(f64::from(cell.soc_permille()) / 10.0),
                cell.ocv_mv(),
                d.bwire.charger_ma,
                d.bwire.load_ma
            ),
            _ => {
                let raw = d.uem.adc_read(ngfxe_pmic_uem::ADC_CH_VBAT);
                format!(
                    "battery   pinned: VBAT reads 0x{raw:03X}, {} mV by the phone's default calibration (--battery PCT \
                     for a cell that charges)",
                    ngfxe_part_power::vbat_mv(raw)
                )
            }
        }
    }

    /// `sim`.
    #[must_use]
    pub(crate) fn sim_line(&self) -> String {
        let d = &self.fab.d;
        format!(
            "sim       {}",
            match d.card.as_ref() {
                Some(c) if c.backend().chv1_enabled() => "built-in test card, PIN enabled",
                Some(_) => "built-in test card, PIN disabled",
                None => "NONE (empty holder)",
            }
        )
    }

    /// `mic` for the `--mic` file, printed under `--quiet` too.
    #[must_use]
    pub(crate) fn mic_line(&self, path: &str) -> String {
        let n = self.fab.d.mic.samples().len();
        format!(
            "mic       {path}: {:.2} s, heard from its start each time the DSP listens",
            n as f64 / f64::from(ngfxe_part_audio::MIC_RATE)
        )
    }

    /// `mic` for a live microphone (`--mic live`).
    #[must_use]
    pub(crate) fn mic_live_line(&self) -> String {
        format!(
            "mic       live: the host's microphone, heard as it speaks ({} Hz in guest time, taken in while the DSP \
             listens)",
            ngfxe_part_audio::MIC_RATE
        )
    }

    /// Whether the watchdog is strict and interrupts are delivered, as built (`RunKnobs::wdt_strict`,
    /// `UppOptions::irq_deliver`).
    fn built_switches(&self) -> (bool, bool) {
        let f = &self.fab;
        (f.d.uem.destructive_watchdog, f.sw.irq_deliver)
    }

    /// `chipset`, `watchdog`, `irq` and `regevent`.
    #[must_use]
    pub(crate) fn chipset_lines(&self) -> Vec<String> {
        let blocks = crate::BLOCKS.len();
        let scratch = self.fab.d.scratch.len();
        let (wdt_strict, irq_deliver) = self.built_switches();
        alloc::vec![
            format!(
                "chipset   upp8m, {blocks} blocks ({} modelled, {scratch} scratch -- each announced on its first access)",
                blocks - scratch
            ),
            String::from(if wdt_strict {
                "watchdog  strict -- a starvation latches power off"
            } else {
                "watchdog  PERMISSIVE [debug] -- a starvation is counted and re-armed (--wdt-permissive)"
            }),
            String::from(if irq_deliver {
                "irq       delivery ON"
            } else {
                "irq       delivery OFF (--no-irq-deliver)"
            }),
            String::from(
                "regevent  int 0x407 when the sleep clock counter reaches RET; the DSP registers its wake-ups from its \
                 L1 schedule (paging DRX)"
            ),
        ]
    }

    /// `osmo`: the trace window, or its absence.
    #[must_use]
    pub(crate) fn osmo_line(&self) -> String {
        if let Some(w) = self.fab.d.osmo.as_ref().map(|o| o.config()) {
            format!(
                "osmo      0x{:08X} + 0x{:X}, {} ports  (--no-osmo to leave it unmapped)",
                w.base(),
                w.window_size(),
                w.port_count()
            )
        } else {
            String::from("osmo      OFF (--no-osmo) -- writes will appear in the unmapped report")
        }
    }

    /// The mixer's report, and the microphone's built-in sample once heard.
    #[must_use]
    pub(crate) fn audio_report(&self) -> Vec<String> {
        let d = &self.fab.d;
        let mut out = lines(|t| self.write_audio_report(t));
        if d.mic_default && !d.mic.samples().is_empty() {
            let m = &ngfxe_sounds::MIC_TEST_PHRASE;
            out.push(format!(
                "audio     microphone: the built-in sample, \"{}\" ({}), {:.2} s from the phone's first listening, \
                 again {} s after its end",
                m.title,
                m.author,
                d.mic.samples().len() as f64 / f64::from(ngfxe_part_audio::MIC_RATE),
                crate::sounds::MIC_PAUSE / ngfxe_part_audio::MIC_RATE as usize
            ));
        }
        out
    }

    /// With `--battery`, the cell integrated to the end and its line, printed under `--quiet` too.
    pub(crate) fn battery_end_line(&mut self, facts: &BoardFacts) -> Option<String> {
        let hz = facts.machine_hz as f64;
        let f = &mut *self.fab;
        let now = f.cx.now;
        let d = &mut *f.d;
        let cell = d.battery.as_mut()?;
        d.bwire
            .on_charge(cell, now, crate::ports::switch(d.uem.charge_switch(now)));
        Some(format!(
            "battery   {}% (OCV {} mV) at the end; {} mAh in, {} mAh out",
            f1(f64::from(cell.soc_permille()) / 10.0),
            cell.ocv_mv(),
            f1(cell.in_q() as f64 / 3600.0 / hz),
            f1(cell.out_q() as f64 / 3600.0 / hz)
        ))
    }

    /// The power history, when anything happened; printed under `--quiet` too.
    #[must_use]
    pub(crate) fn power_summary(&self) -> Option<String> {
        let f = &*self.fab;
        f.power.summary(f.cx.now, f.cx.steps)
    }

    /// The aborts the CPU took, when it took any; printed under `--quiet` too.
    #[must_use]
    pub(crate) fn aborts_line(&self) -> Option<String> {
        let b = self.cpu().binding();
        let n = b.n_dabt + b.n_pabt;
        if n == 0 {
            return None;
        }
        let mut s = format!(
            "aborts    {} data, {} prefetch, each taken into the guest's vector",
            b.n_dabt, b.n_pabt
        );
        let both = [&b.first_abort, &b.last_abort];
        for (k, a) in both.iter().take(if n > 1 { 2 } else { 1 }).enumerate() {
            let _ = write!(
                s,
                "; the {} at step {}: {} 0x{:08X} at pc 0x{:08X} ({})",
                if k == 0 { "first" } else { "last" },
                a.step,
                if a.prefetch {
                    "fetch"
                } else if a.is_write {
                    "write"
                } else {
                    "read"
                },
                a.addr,
                a.pc,
                a.source.as_str()
            );
        }
        Some(s)
    }

    /// `steps` … `irq`, not under `--quiet`. The vector at `0x38` is read as four counted byte reads, as recorded.
    pub(crate) fn run_report(&mut self, facts: &BoardFacts) -> Vec<String> {
        let hz = facts.machine_hz as f64;
        let (wdt_strict, irq_deliver) = self.built_switches();
        let mut out = Vec::new();
        {
            let n = &*self;
            let f = &*n.fab;
            let cpu = n.cpu();
            let b = cpu.binding();
            out.push(format!("steps     {}", f.cx.steps));
            out.push(format!("pc        0x{:08X}", cpu.gpr(ngfxe_cpu_arm::PC)));
            out.push(format!("trace     {} record(s)", n.trace_records()));
            let c = f.cx.fx.counters();
            out.push(format!(
                "unknown   {} read(s), {} write(s)",
                c.n_unknown_reads, c.n_unknown_writes
            ));
            out.push(format!("invariant {} violated", c.n_invariant_fail));
            let mut imms = String::new();
            for k in 0..b.swi_imm.len() {
                if b.swi_imm_n[k] == 0 || imms.len() >= 120 {
                    break;
                }
                let _ = write!(
                    imms,
                    "{}0x{:X} x{}",
                    if k == 0 { " (" } else { ", " },
                    b.swi_imm[k],
                    b.swi_imm_n[k]
                );
            }
            if !imms.is_empty() {
                imms.push_str(if b.n_swi_other != 0 { ", more)" } else { ")" });
            }
            out.push(format!(
                "cpu       swi={}{imms}{}  undef={}  dabt={}  pabt={}  fetch-sentinel={}  cp15-noop={}",
                b.n_swi,
                if b.swi_nop { " [NO-OP]" } else { "" },
                b.n_undef,
                b.n_dabt,
                b.n_pabt,
                b.n_fetch_sentinel,
                b.n_cp15_hits
            ));
            let mut trip = String::new();
            let _ = cpu.trip().report(&mut trip);
            out.extend(split(&trip));
            let u = &f.d.uem;
            out.push(format!(
                "uem-wdog  armed={} timeout={}s reloads={} starvations={}  ({})",
                if u.wd_armed { "yes" } else { "NO" },
                u.wd_timeout_s,
                u.n_wd_reloads,
                u.n_wd_starvations,
                if wdt_strict { "strict" } else { "permissive" }
            ));
            let nor = &f.d.nor.nor;
            out.push(format!("nor       program={} erase={}", nor.n_program, nor.n_erase));
            out.push(format!(
                "nor       busy: program {:.3} s, erase {:.3} s  suspend={} (late {}) resume={}  t_program={} \
                 t_erase={}/{} t_suspend={} ticks",
                nor.t_busy_program as f64 / hz,
                nor.t_busy_erase as f64 / hz,
                nor.n_suspend,
                nor.n_suspend_late,
                nor.n_resume,
                nor.cfg.t_program,
                nor.cfg.t_erase,
                nor.cfg.t_erase_small,
                nor.cfg.t_suspend
            ));
            let r = &f.run;
            out.push(format!(
                "nor       fetch-while-not-array={}  rww-fetches={}  irq-while-busy={} fiq-while-busy={}",
                r.n_nor_bad_fetch, r.n_nor_rww_fetch, r.n_irq_nor_busy, r.n_fiq_nor_busy
            ));
            out.extend(split(&format!("{}", f.view.unmapped_report())));
            out.extend(f.obs.poll.report());
        }
        if irq_deliver {
            let vend = {
                let f = &mut *self.fab;
                (0x38u32..0x3C).fold(0u32, |v, a| (v << 8) | (f.read(By::Runner(0), 1, a) & 0xFF))
            };
            let n = &*self;
            let cpu = n.cpu();
            let r = &n.fab.run;
            let cpsr = cpu.cpsr();
            out.push(format!(
                "irq       vector[0x38] at end = 0x{vend:08X}{}  cpsr I={} F={}",
                if vend != 0 { "  <- INSTALLED" } else { "  <- still NULL" },
                u32::from(cpsr & ngfxe_cpu_arm::psr::I != 0),
                u32::from(cpsr & ngfxe_cpu_arm::psr::F != 0)
            ));
            out.push(format!(
                "irq       cpsr.I set={} clr={}  last-set pc=0x{:08X} lr=0x{:08X} @{}  last-clr pc=0x{:08X} @{}",
                r.n_i_set, r.n_i_clr, r.i_set_pc, r.i_set_lr, r.i_set_step, r.i_clr_pc, r.i_clr_step
            ));
            out.push(format!(
                "irq       cpu mode=0x{:02X} pc=0x{:08X}",
                cpsr & 0x1F,
                cpu.exec_pc()
            ));
            out.push(if r.n_irq_delivered != 0 {
                format!(
                    "irq       delivered={}  first@step={}  vector-at-first=0x{:08X}",
                    r.n_irq_delivered, r.irq_first_step, r.irq_first_vec
                )
            } else {
                String::from("irq       delivered=0  (nothing to capture)")
            });
        }
        out
    }

    /// The SoC's report.
    #[must_use]
    pub(crate) fn chipset_report(&self) -> Vec<String> {
        lines(|t| self.write_chipset_report(t))
    }

    /// The camera's report, with a camera.
    #[must_use]
    pub(crate) fn camera_report(&self) -> Vec<String> {
        lines(|t| match self.fab.d.cam.as_ref() {
            Some(c) => c.report(t),
            None => Ok(()),
        })
    }

    /// The DSP's report.
    #[must_use]
    pub(crate) fn dsp_report(&self) -> Vec<String> {
        lines(|t| self.write_dsp_report(t))
    }

    /// The report of the network the node's radio camps on (the `vnet` part).
    #[must_use]
    pub(crate) fn network_report(&self) -> Vec<String> {
        lines(|t| self.fab.d.net.report(t))
    }

    /// The MDI window's two report lines.
    #[must_use]
    pub(crate) fn mdi_report(&self) -> Vec<String> {
        let f = &self.fab;
        lines(|t| f.d.mdi.report(f.stores.bytes(f.ids.mdi), t))
    }

    /// The boot ROM's report: the entries with their calls, the undeclared ones reached.
    #[must_use]
    pub(crate) fn bootrom_report(&self) -> Vec<String> {
        lines(|t| self.fab.rom.write_report(t))
    }

    /// The panel's three lines, with a panel.
    #[must_use]
    pub(crate) fn lcd_report(&self) -> Vec<String> {
        let Some(l) = self.fab.d.lcd.as_ref() else {
            return Vec::new();
        };
        let v = *l.view();
        let mut painted = 0u32;
        for r in 0..v.rows {
            for c in 0..v.cols {
                if l.view_pixel(r, c) != 0 {
                    painted += 1;
                }
            }
        }
        let driven = (0..v.rows).filter(|&r| l.row_driven(v.org_row + r)).count();
        alloc::vec![
            format!(
                "lcd       cmds={} params={} unknown-cmds={} pixels={} dropped={} reads: starved={} repeat={}  fbgen={}",
                l.n_cmds,
                l.n_params,
                l.n_unknown_cmds,
                l.n_pixels,
                l.n_pixels_dropped,
                l.n_starved_reads,
                l.n_repeat_reads,
                l.fb_generation
            ),
            format!(
                "lcd       display_on={} sleep_out={} booster={} inverted={} allpon={} reset_pin={} colmod=0x{:02X} \
                 madctl=0x{:02X} painted={painted}/{}",
                u8::from(l.display_on),
                u8::from(l.sleep_out),
                u8::from(l.booster_on),
                u8::from(l.inverted),
                u8::from(l.all_pixels_on),
                u8::from(l.reset_pin),
                l.colmod,
                l.madctl,
                u32::from(v.rows) * u32::from(v.cols)
            ),
            format!(
                "lcd       glass: {} mode, PTLAR {}..{}, idle={}; visible rows driven {driven}/{}",
                if l.partial_mode { "partial" } else { "normal" },
                l.ptl_start,
                l.ptl_end,
                u8::from(l.idle_mode),
                v.rows
            ),
        ]
    }

    /// The boot guard's `FOLD` lines, printed under `--quiet` too.
    #[must_use]
    pub(crate) fn fold_lines(&self) -> Vec<String> {
        self.fab.run.guard.report().collect()
    }
}
