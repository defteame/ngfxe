// SPDX-License-Identifier: MPL-2.0

//! The instance's end-of-run lines.

use super::*;

impl Lead3Instance {
    /// The fabric's end-of-run lines: the DSP's accesses by view, the flash while busy, its bus errors, its timing, the
    /// rings' gate, the banks it reached that the MCU held, and what it met that nothing decodes. The ports no model
    /// declares are the RHEA latch's line, in the SoC's report.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let m = self.views[MEM].counters();
        let i = self.views[IO].counters();
        writeln!(
            f,
            "dsp-mem   {} read(s) {} write(s), {} unmapped; io {} read(s) {} write(s), {} unmapped{}; flash busy: {} \
             fetch(es), {} read(s) refused",
            m.n_reads,
            m.n_writes,
            m.n_unmapped,
            i.n_reads,
            i.n_writes,
            i.n_unmapped,
            if self.io_attached() {
                ""
            } else {
                " (no RHEA bus attached)"
            },
            self.n_flash_fetch_busy,
            self.n_flash_read_busy
        )?;
        for (pc, n) in &self.bus_errors {
            writeln!(f, "dsp-mem   {n} bus error(s) at pc 0x{pc:06X}, gone on from")?;
        }
        let t = self.timing;
        writeln!(
            f,
            "dsp-time  {} while DSPPLL is unlocked; waits: a NOR access {} master tick(s), a further word of its burst \
             {}, a shared RAM's {}; the instruction cache serves {} ([S])",
            if t.bypass {
                "the PLL's reference"
            } else {
                "the core's default until the first rated lock"
            },
            t.nor,
            t.nor_burst,
            t.shared,
            match t.cache {
                CacheRegions::None => "nothing",
                CacheRegions::Nor => "the NOR",
                CacheRegions::External => "the NOR and the banks",
            }
        )?;
        writeln!(
            f,
            "dsp-rings the rings' gate (SSSR bit 0): {}; {} API RAM access(es) stalled ([S])",
            match self.rings {
                RingsGate::Off => "off",
                RingsGate::Access => "the DSP's API RAM accesses stall while it is clear (reading b)",
                RingsGate::Run => "the DSP is held while it is clear (reading a)",
            },
            self.n_stalled
        )?;
        let mut any = false;
        for (n, x) in self.foreign.iter().enumerate() {
            if x.reads + x.writes != 0 {
                if !any {
                    f.write_str("dsp-banks the DSP in banks the MCU held:")?;
                    any = true;
                }
                write!(f, " {n}: r={} w={}", x.reads, x.writes)?;
            }
        }
        if any {
            writeln!(f)?;
        }
        for v in &self.views {
            if v.counters().n_unmapped != 0 {
                write!(f, "{}", v.unmapped_report())?;
            }
        }
        Ok(())
    }
}
