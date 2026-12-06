// SPDX-License-Identifier: MPL-2.0

//! The run report's lines: the block's and its sources'.

use super::*;

impl Ctsi {
    /// The CTSI's part of the end-of-run report. The scenario checker parses its `ctsi: unmasked …` line.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let live = self.poll_irq();
        write!(
            f,
            "ctsi: irq_en={} fiq_en={} live_id=",
            i32::from(self.irq_enabled),
            i32::from(self.fiq_enabled)
        )?;
        if live == IRQ_NONE {
            f.write_str("none")?;
        } else {
            write!(f, "0x{live:03X}")?;
        }
        write!(
            f,
            "  immcvr={} max={} stray-pop={} reset-absorbed={} fmmcvr={}",
            self.immcvr, self.immcvr_max, self.n_immr_stray_pop, self.n_immr_reset_absorbed, self.fmmcvr
        )?;
        write!(f, "  immr off={} on={}", self.n_immr_off, self.n_immr_on)?;
        if self.n_immr_off != 0 {
            write!(f, "  last-off pc=0x{:08X} @{}", self.immr_off_pc, self.immr_off_at)?;
        }
        if self.n_immr_on != 0 {
            write!(f, "  last-on pc=0x{:08X} @{}", self.immr_on_pc, self.immr_on_at)?;
        }
        for (k, &n) in self.n_immr_cmd.iter().enumerate() {
            if n != 0 && k != 0x8 && k != 0x0 && k != 0x4 {
                write!(f, "  immr-cmd-0x{k:X} x{n}[U]")?;
            }
        }
        f.write_str("\n")?;
        writeln!(
            f,
            "ctsi: matches={} raises={} lowers={}",
            self.n_match, self.n_raise, self.n_lower
        )?;
        writeln!(
            f,
            "ctsi: regevent 0x407 raises={}  scc=0x{:05X} ret=0x{:05X} dsp-writes={} mcu-writes={}  dspgptr=0x{:04X}",
            self.n_regev,
            self.scc,
            self.ret,
            self.n_ret_dsp_writes,
            self.n_ret_mcu_writes.wrapping_add(self.n_gptr_mcu_writes),
            self.dspgptr
        )?;
        writeln!(
            f,
            "ctsi: call-timer 0x40F raises={} word=0x{:04X} period={} ticks {}",
            self.n_ct_ticks,
            self.ctcwcr,
            self.call_timer_period(),
            if self.ct_running { "running" } else { "stopped" }
        )?;
        writeln!(
            f,
            "ctsi: mcu-clock stops={} (deep {}) wakes={}  stopped {} ticks{}",
            self.n_mcu_stops,
            self.n_mcu_deep_stops,
            self.n_mcu_wakes,
            self.mcu_stopped_ticks,
            if self.mcu_clock_on() { "" } else { "  (stopped now)" }
        )?;
        self.write_sources(f)?;
        writeln!(
            f,
            "ctsi: mtplr=0x{:04X} mtcr=0x{:04X} mtitr=0x{:04X} input_period={} edges={} incs={}",
            self.mtplr, self.mtcr, self.mtitr, self.input_period, self.n_input_edges, self.n_mtcr_incs
        )
    }

    /// Every source the firmware unmasked, marked `*` when nothing has raised it and `~` for the level-high software
    /// interrupts.
    ///
    /// # Errors
    ///
    /// The writer's.
    fn write_sources(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let (mut n_unmasked, mut n_silent) = (0u32, 0u32);
        f.write_str("ctsi: unmasked")?;
        for r in &SRC_RUNS {
            let g = usize::from(r.group);
            for n in 0..u32::from(r.count) {
                let m: u16 = 1 << (u32::from(r.first_bit) - n);
                if self.ever_unmasked[g] & m == 0 {
                    continue;
                }
                let level = g == 2 && SWINT_MASK & m != 0;
                let raised = self.ever_raised[g] & m != 0;
                n_unmasked += 1;
                if !raised && !level {
                    n_silent += 1;
                }
                write!(
                    f,
                    " {}0x{:03X}{}",
                    if g < FIQ_GROUPS { "fiq:" } else { "" },
                    u32::from(r.first_id) + n,
                    if level {
                        "~"
                    } else if raised {
                        ""
                    } else {
                        "*"
                    }
                )?;
            }
        }
        writeln!(
            f,
            "\nctsi: {n_unmasked} source(s) unmasked, {n_silent} never raised (*); ~ = level-high software int; fiq: = \
             hw_fiq id"
        )
    }
}
