// SPDX-License-Identifier: MPL-2.0

//! `--speed-every`'s meter: the host's steps per second over a period and over the run (the `speed` lines). It
//! measures the host, never the phone: the session marks the steps, this side keeps the clock.
//!
//! The meter reads only the wall clock (`Instant`). Its line gives the wall time and, where a CPU figure would stand,
//! the words `ngfxe-bench`'s meter prints on a host with no process CPU clock, which `ngfxe-bench ab` reads as a run
//! compared by wall time alone.

use std::time::Instant;

/// The `--speed-every` meter: the wall time at the run's first step and at the last report.
pub(super) struct SpeedMeter {
    t0: Instant,
    s0: u64,
    tl: Instant,
    sl: u64,
}

impl SpeedMeter {
    /// A meter from the run's first step.
    pub(super) fn new(steps: u64) -> SpeedMeter {
        let t = Instant::now();
        SpeedMeter {
            t0: t,
            s0: steps,
            tl: t,
            sl: steps,
        }
    }

    /// The `speed` line at `steps`: the period since the last report, or the whole run.
    pub(super) fn line(&mut self, steps: u64, whole: bool) -> String {
        let t = Instant::now();
        let ds = steps.wrapping_sub(if whole { self.s0 } else { self.sl });
        let w = t.duration_since(if whole { self.t0 } else { self.tl }).as_secs_f64();
        self.tl = t;
        self.sl = steps;
        line(steps, whole, ds, w)
    }
}

/// The `speed` line of `ds` steps in `w` seconds of wall time, ending at `steps`: the whole run's, or a period's; no
/// CPU figure, as no CPU clock is read.
fn line(steps: u64, whole: bool, ds: u64, w: f64) -> String {
    let rate = if w > 0.0 { ds as f64 / w / 1e6 } else { 0.0 };
    format!(
        "speed     {}{} steps: {rate:.2} M/s of wall time ({w:.3} s), no process CPU clock on this host",
        if whole { "the run, " } else { "step " },
        if whole { ds } else { steps },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines' text: a period's names the step it ends at, the whole run's its step count; each gives the wall time
    /// and no CPU figure, in the bench's words for a host with no CPU clock (`ngfxe-bench`'s `ab::parse_run_line`).
    #[test]
    fn the_speed_lines_say_they_are_wall_time() {
        assert_eq!(
            line(25_001_984, false, 25_000_000, 0.5),
            "speed     step 25001984 steps: 50.00 M/s of wall time (0.500 s), no process CPU clock on this host"
        );
        assert_eq!(
            line(400_000_000, true, 400_000_000, 4.0),
            "speed     the run, 400000000 steps: 100.00 M/s of wall time (4.000 s), no process CPU clock on this host"
        );
        assert_eq!(
            line(10, true, 0, 0.0),
            "speed     the run, 0 steps: 0.00 M/s of wall time (0.000 s), no process CPU clock on this host"
        );
    }

    /// The meter counts from its first step: the whole run's steps, a period's end.
    #[test]
    fn the_meter_counts_from_its_first_step() {
        let mut m = SpeedMeter::new(100);
        assert!(m.line(150, false).starts_with("speed     step 150 steps: "));
        assert!(m.line(300, true).starts_with("speed     the run, 200 steps: "));
    }
}
