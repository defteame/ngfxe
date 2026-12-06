// SPDX-License-Identifier: MPL-2.0

//! The interleaved A/B: two commands run alternately (A, B, A, B …), each a process that reports its run in the whole-
//! run `speed` line (steps, wall and process CPU seconds, without the start-up). It compares each side's median and the
//! median of the rounds' ratios ([`AbResult::paired`]). On a shared host CPU time is what a run costs, and alternating
//! keeps a change of the host's load from favouring one side. A side whose line has no CPU figure (`ngfxe run` reads
//! only the wall clock) is compared by its wall time.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// A command: a program and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cmd {
    /// The program.
    pub(crate) exe: PathBuf,
    /// Its arguments.
    pub(crate) args: Vec<String>,
}

impl Cmd {
    /// The command line, for a log.
    pub(crate) fn line(&self) -> String {
        format!("{} {}", self.exe.display(), self.args.join(" "))
    }
}

/// One run's report.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Sample {
    /// Steps run.
    pub(crate) steps: u64,
    /// Wall seconds of the run.
    pub(crate) wall: f64,
    /// Process CPU seconds of the run (`None`: the side read no such clock — its host has none, or it is `ngfxe run`).
    pub(crate) cpu: Option<f64>,
}

impl Sample {
    /// M steps per second of CPU time (of wall time where there is no CPU clock).
    pub(crate) fn rate(&self) -> f64 {
        let s = self.cpu.unwrap_or(self.wall);
        if s > 0.0 {
            self.steps as f64 / s / 1e6
        } else {
            f64::INFINITY
        }
    }
}

/// The number in `s` just before `unit` (`"(0.281 s)"` → 0.281 when `unit` is `" s)"` and the text is after `(`).
fn seconds_in(part: &str) -> Option<f64> {
    let open = part.rfind('(')?;
    let close = part[open..].find(" s)")? + open;
    part[open + 1..close].trim().parse().ok()
}

/// Parses the whole-run line: `speed     the run, N steps: X M/s of wall time (W s), Y M/s of CPU time (P s)`; without
/// a CPU clock (always so for `ngfxe run`) its second half says so.
pub(crate) fn parse_run_line(stdout: &str) -> Option<Sample> {
    let line = stdout.lines().rev().find(|l| l.starts_with("speed     the run, "))?;
    let rest = line.strip_prefix("speed     the run, ")?;
    let (steps, rest) = rest.split_once(" steps: ")?;
    let steps = steps.trim().parse().ok()?;
    let (wall_part, cpu_part) = rest.split_once("),")?;
    let wall = seconds_in(&format!("{wall_part})"))?;
    let cpu = seconds_in(cpu_part);
    Some(Sample { steps, wall, cpu })
}

/// The deterministic proxy's line of a run (`proxy     steps=… item16b=…`, [`crate::machine::Proxy`]): its counts as
/// printed; `None` for a side that prints none (a base older than the proxy).
pub(crate) fn parse_proxy(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("proxy     "))
        .map(|p| p.trim().to_owned())
}

/// The wait-loop skip's line of a run (`waitloop  dspskips=… dspskipped=… (compared)`, [`crate::machine::Proxy::
/// waitloop`]): its counts, and whether the run says they are deterministic (`None`: a run that prints
/// none — HLE mode, or a base older than the line, whose proxy carried them).
pub(crate) fn parse_waitloop(stdout: &str) -> Option<(String, bool)> {
    let l = stdout.lines().rev().find_map(|l| l.strip_prefix("waitloop  "))?;
    let compared = l.ends_with(crate::machine::WAITLOOP_COMPARED);
    let counts: Vec<&str> = l.split_whitespace().filter(|w| w.contains('=')).collect();
    Some((counts.join(" "), compared))
}

/// How two proxies differ: each count that moved, `key A -> B (+d)`; empty when they are the same.
pub(crate) fn proxy_changes(a: &str, b: &str) -> Vec<String> {
    let kv = |s: &str| -> Vec<(String, String)> {
        s.split_whitespace()
            .filter_map(|w| w.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect()
    };
    let (ka, kb) = (kv(a), kv(b));
    let mut out = Vec::new();
    for (k, va) in &ka {
        match kb.iter().find(|(x, _)| x == k) {
            Some((_, vb)) if vb == va => {}
            Some((_, vb)) => match (va.parse::<i128>(), vb.parse::<i128>()) {
                (Ok(x), Ok(y)) => out.push(format!("{k} {va} -> {vb} ({:+})", y - x)),
                _ => out.push(format!("{k} {va} -> {vb}")),
            },
            None => out.push(format!("{k} only in A")),
        }
    }
    for (k, _) in &kb {
        if !ka.iter().any(|(x, _)| x == k) {
            out.push(format!("{k} only in B"));
        }
    }
    out
}

/// What a run printed beside its timing: its proxy line, and its wait-loop skip's line ([`parse_waitloop`]).
pub(crate) type Printed = (Option<String>, Option<(String, bool)>);

/// Runs `c` once and reads its report: its sample, its proxy line and its wait-loop line.
///
/// # Errors
///
/// The program did not start, failed, or printed no whole-run line.
pub(crate) fn run_once_proxy(c: &Cmd) -> Result<(Sample, Printed), String> {
    let out = Command::new(&c.exe)
        .args(&c.args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run {}: {e}", c.exe.display()))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        return Err(format!(
            "{} exited {}: {}",
            c.line(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let sample =
        parse_run_line(&stdout).ok_or_else(|| format!("{} printed no `speed     the run, …` line", c.line()))?;
    Ok((sample, (parse_proxy(&stdout), parse_waitloop(&stdout))))
}

/// The median of `v` (the mean of the middle two for an even count); NaN for none.
pub(crate) fn median(v: &[f64]) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let n = s.len();
    if n % 2 == 1 {
        s[n / 2]
    } else {
        f64::midpoint(s[n / 2 - 1], s[n / 2])
    }
}

/// What an A/B measured.
#[derive(Clone, Debug, Default)]
pub(crate) struct AbResult {
    /// A's samples, in run order.
    pub(crate) a: Vec<Sample>,
    /// B's samples, in run order.
    pub(crate) b: Vec<Sample>,
    /// A's proxy lines, in run order (`None`: the run printed none).
    pub(crate) a_proxy: Vec<Option<String>>,
    /// B's.
    pub(crate) b_proxy: Vec<Option<String>>,
    /// A's wait-loop lines, in run order ([`parse_waitloop`]).
    pub(crate) a_wait: Vec<Option<(String, bool)>>,
    /// B's.
    pub(crate) b_wait: Vec<Option<(String, bool)>>,
}

impl AbResult {
    /// A's median rate (M steps per second of CPU time; of wall time for a run with no CPU figure).
    pub(crate) fn a_rate(&self) -> f64 {
        median(&self.a.iter().map(Sample::rate).collect::<Vec<_>>())
    }

    /// B's median rate.
    pub(crate) fn b_rate(&self) -> f64 {
        median(&self.b.iter().map(Sample::rate).collect::<Vec<_>>())
    }

    /// B's median rate of wall time (M steps per wall second): what a person waits for. With the translator's compiler
    /// thread, CPU time counts both threads, and the wall is the measure of real time.
    pub(crate) fn b_wall_rate(&self) -> f64 {
        Self::wall_rate(&self.b)
    }

    /// A's median rate of wall time.
    pub(crate) fn a_wall_rate(&self) -> f64 {
        Self::wall_rate(&self.a)
    }

    fn wall_rate(v: &[Sample]) -> f64 {
        median(
            &v.iter()
                .map(|s| {
                    if s.wall > 0.0 {
                        s.steps as f64 / s.wall / 1e6
                    } else {
                        f64::INFINITY
                    }
                })
                .collect::<Vec<_>>(),
        )
    }

    /// B over A: the medians' ratio (B's speed as a multiple of A's).
    pub(crate) fn ratio(&self) -> f64 {
        self.b_rate() / self.a_rate()
    }

    /// The median of B over A round by round. A round's two runs ran back to back under one load of the host, so a
    /// change of the load between rounds moves both runs of a round, not their ratio; it can move the two sides'
    /// medians apart (a run is up to twice as long at 100 % load as at 70 %).
    pub(crate) fn paired(&self) -> f64 {
        median(
            &self
                .a
                .iter()
                .zip(&self.b)
                .map(|(a, b)| b.rate() / a.rate())
                .collect::<Vec<_>>(),
        )
    }

    /// B over A by the wall clock, round by round (the median of the ratios), and of the medians: what a person waits
    /// for, the CPU time of other threads (the translator's compiler thread) aside.
    pub(crate) fn wall_paired(&self) -> (f64, f64) {
        let rate = |s: &Sample| {
            if s.wall > 0.0 {
                s.steps as f64 / s.wall
            } else {
                f64::INFINITY
            }
        };
        let paired = median(
            &self
                .a
                .iter()
                .zip(&self.b)
                .map(|(a, b)| rate(b) / rate(a))
                .collect::<Vec<_>>(),
        );
        let a = median(&self.a.iter().map(rate).collect::<Vec<_>>());
        let b = median(&self.b.iter().map(rate).collect::<Vec<_>>());
        (paired, b / a)
    }

    /// B over A of each round.
    pub(crate) fn ratios(&self) -> Vec<f64> {
        self.a.iter().zip(&self.b).map(|(a, b)| b.rate() / a.rate()).collect()
    }

    /// The median CPU seconds of a side's runs (a run's wall seconds where it gave no CPU figure).
    pub(crate) fn cpu_s(v: &[Sample]) -> f64 {
        median(&v.iter().map(|s| s.cpu.unwrap_or(s.wall)).collect::<Vec<_>>())
    }

    /// What the rates compared: CPU time where every run gave it, wall time where none did (`ngfxe run`'s sides),
    /// else each run's own.
    pub(crate) fn measure(&self) -> &'static str {
        let mut runs = self.a.iter().chain(&self.b);
        if runs.clone().all(|s| s.cpu.is_some()) {
            "CPU time"
        } else if runs.all(|s| s.cpu.is_none()) {
            "wall time: no CPU figure on either side"
        } else {
            "CPU time where a run gave it, else wall time"
        }
    }
}

/// `reps` rounds of A then B (B then A on odd rounds, so neither always runs first), each reported to `log`.
///
/// # Errors
///
/// A run's failure.
pub(crate) fn interleave(a: &Cmd, b: &Cmd, reps: usize, mut log: impl FnMut(&str)) -> Result<AbResult, String> {
    let mut r = AbResult::default();
    for k in 0..reps.max(1) {
        let order: [(&Cmd, bool); 2] = if k % 2 == 0 {
            [(a, true), (b, false)]
        } else {
            [(b, false), (a, true)]
        };
        for (c, is_a) in order {
            let (s, (proxy, wait)) = run_once_proxy(c)?;
            log(&rep_line(is_a, k, &s));
            if is_a {
                r.a.push(s);
                r.a_proxy.push(proxy);
                r.a_wait.push(wait);
            } else {
                r.b.push(s);
                r.b_proxy.push(proxy);
                r.b_wait.push(wait);
            }
        }
    }
    Ok(r)
}

/// `reps` runs of B alone (a class its A cannot run), each reported to `log`.
///
/// # Errors
///
/// A run's failure.
pub(crate) fn alone(b: &Cmd, reps: usize, mut log: impl FnMut(&str)) -> Result<AbResult, String> {
    let mut r = AbResult::default();
    for k in 0..reps.max(1) {
        let (s, (proxy, wait)) = run_once_proxy(b)?;
        log(&rep_line(false, k, &s));
        r.b.push(s);
        r.b_proxy.push(proxy);
        r.b_wait.push(wait);
    }
    Ok(r)
}

/// A round's log line: the side, the round, its steps, its CPU seconds (or that its line gave none), its wall seconds
/// and its rate.
fn rep_line(is_a: bool, k: usize, s: &Sample) -> String {
    let cpu = s
        .cpu
        .map_or_else(|| String::from("no CPU figure"), |c| format!("{c:.3} s CPU"));
    format!(
        "  {} rep {}: {} steps, {cpu}, {:.3} s wall, {:.2} M/s",
        if is_a { "A" } else { "B" },
        k + 1,
        s.steps,
        s.wall,
        s.rate()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_run_line_parses() {
        let s = parse_run_line(
            "speed     step 25001984 steps: 43.91 M/s of wall time (0.569 s), 48.49 M/s of CPU time (0.516 s)\n\
             speed     the run, 400000000 steps: 91.92 M/s of wall time (4.352 s), 105.35 M/s of CPU time (3.797 s)\n\
             speed     the sleep skipped 300999 time(s), 198389084 steps in all; 200548760 plain step(s)\n",
        )
        .unwrap();
        assert_eq!(s.steps, 400_000_000);
        assert!((s.wall - 4.352).abs() < 1e-9);
        assert_eq!(s.cpu, Some(3.797));
        let n = parse_run_line(
            "speed     the run, 10 steps: 1.00 M/s of wall time (0.010 s), no process CPU clock on this host\n",
        )
        .unwrap();
        assert_eq!(n.cpu, None);
        assert!(parse_run_line("nothing").is_none());
        // `ngfxe run --speed-every`'s lines: the wall time alone, so a side of it is compared by its wall rate
        let cli = parse_run_line(
            "speed     step 25001984 steps: 50.00 M/s of wall time (0.500 s), no process CPU clock on this host\n\
             speed     the run, 400000000 steps: 100.00 M/s of wall time (4.000 s), no process CPU clock on this host\n",
        )
        .unwrap();
        assert_eq!((cli.steps, cli.wall, cli.cpu), (400_000_000, 4.0, None));
        assert!((cli.rate() - 100.0).abs() < 1e-9);
    }

    /// A round with no CPU figure is logged as one, not as NaN seconds, and the report names the time it compared.
    #[test]
    fn the_report_says_which_time_it_compared() {
        let cpu = Sample {
            steps: 100_000_000,
            wall: 2.0,
            cpu: Some(1.0),
        };
        let wall = Sample { cpu: None, ..cpu };
        assert_eq!(
            rep_line(true, 0, &cpu),
            "  A rep 1: 100000000 steps, 1.000 s CPU, 2.000 s wall, 100.00 M/s"
        );
        assert_eq!(
            rep_line(false, 1, &wall),
            "  B rep 2: 100000000 steps, no CPU figure, 2.000 s wall, 50.00 M/s"
        );
        let of = |a: Sample, b: Sample| AbResult {
            a: vec![a],
            b: vec![b],
            ..AbResult::default()
        };
        assert_eq!(of(cpu, cpu).measure(), "CPU time");
        assert_eq!(of(wall, wall).measure(), "wall time: no CPU figure on either side");
        assert_eq!(of(cpu, wall).measure(), "CPU time where a run gave it, else wall time");
    }

    #[test]
    fn the_paired_ratio_holds_when_the_load_changes_between_rounds() {
        let at = |cpu: f64| Sample {
            steps: 100,
            wall: cpu,
            cpu: Some(cpu),
        };
        // B as fast as A in every round; the host's load doubles from the third round on, which B's third run meets
        // and A's does not
        let r = AbResult {
            a: [1.0, 1.0, 1.0, 2.0, 2.0].map(at).to_vec(),
            b: [1.0, 1.0, 2.0, 2.0, 2.0].map(at).to_vec(),
            ..AbResult::default()
        };
        assert!((r.ratio() - 0.5).abs() < 1e-9);
        assert!((r.paired() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn proxies_are_read_and_compared_count_by_count() {
        let out = "speed     the run, 10 steps: 1.00 M/s of wall time (0.010 s), 2.00 M/s of CPU time (0.005 s)\n\
                   proxy     steps=10 general=7 plain=3 item16b=-\n";
        let p = parse_proxy(out).unwrap();
        assert_eq!(p, "steps=10 general=7 plain=3 item16b=-");
        assert!(proxy_changes(&p, &p).is_empty());
        assert_eq!(
            proxy_changes(&p, "steps=10 general=9 plain=1 item16b=4"),
            ["general 7 -> 9 (+2)", "plain 3 -> 1 (-2)", "item16b - -> 4"]
        );
        assert_eq!(proxy_changes("a=1", "b=1"), ["a only in A", "b only in B"]);
        assert_eq!(parse_proxy("no proxy here"), None);
    }

    #[test]
    fn the_wait_loop_line_is_read_with_whether_it_is_compared() {
        let out = format!(
            "proxy     steps=10 dspruns=4
waitloop  dspskips=3 dspskipped=40 {}
",
            crate::machine::WAITLOOP_REPORTED
        );
        assert_eq!(
            parse_waitloop(&out),
            Some((String::from("dspskips=3 dspskipped=40"), false))
        );
        let out = format!(
            "waitloop  dspskips=3 dspskipped=40 {}
",
            crate::machine::WAITLOOP_COMPARED
        );
        assert_eq!(
            parse_waitloop(&out),
            Some((String::from("dspskips=3 dspskipped=40"), true))
        );
        assert_eq!(
            parse_waitloop(
                "proxy     steps=10
"
            ),
            None
        );
        // the proxy line does not carry them (the waitloop line does)
        assert_eq!(
            parse_proxy(
                "proxy     steps=10 dspruns=4
waitloop  dspskips=3 (compared)
"
            )
            .as_deref(),
            Some("steps=10 dspruns=4")
        );
    }

    #[test]
    fn medians() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert!(median(&[]).is_nan());
    }
}
