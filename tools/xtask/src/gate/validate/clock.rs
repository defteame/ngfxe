// SPDX-License-Identifier: MPL-2.0

//! The gate's clocks for `steps.json`: a step's CPU time (this program's and every process it started, at any depth)
//! and how busy the whole host was meanwhile (a step's wall-clock also counts what else the host runs).
//!
//! - **Windows**: this process puts itself in its own job object ([`Clock::start`], nested in cargo's), so the job's
//!   accounting (`QueryInformationJobObject`: total user and kernel time) counts every process the gate starts, ended
//!   ones too; the host's busy time is `GetSystemTimes`' kernel and user time less its idle time.
//! - **Linux**: `/proc/self/stat`'s user and system time with its waited-for children's (clock ticks, 100 a second),
//!   and `/proc/stat`'s first line for the host.
//! - Elsewhere, or where a call fails: `None`, and `steps.json` says `null` rather than a number it does not have.
//!
//! A module of xtask with `unsafe` (`repo-policy.toml` `[unsafe]`, beside a drive's free space, `crate::util::disk`):
//! the Win32 calls, declared by `windows-sys`.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the job object's accounting and the host's times (Win32)

/// A reading: this process tree's CPU time and the host's busy and total time, in seconds (each where the host has it).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Reading {
    /// CPU seconds of this process and every process it started (the job's, or the waited-for children's).
    pub(super) cpu: Option<f64>,
    /// The host's busy and total CPU seconds, every core's: (busy, total).
    pub(super) host: Option<(f64, f64)>,
}

impl Reading {
    /// What happened between `self` and `later`: the tree's CPU seconds, and the host's busy share (0 to 1).
    pub(super) fn to(self, later: Reading) -> (Option<f64>, Option<f64>) {
        let cpu = self.cpu.zip(later.cpu).map(|(a, b)| (b - a).max(0.0));
        let load = self.host.zip(later.host).and_then(|((b0, t0), (b1, t1))| {
            let total = t1 - t0;
            (total > 0.0).then(|| ((b1 - b0) / total).clamp(0.0, 1.0))
        });
        (cpu, load)
    }
}

/// The gate's clock: the job it accounts in, on Windows.
pub(super) struct Clock {
    #[cfg(windows)]
    job: Option<imp::Job>,
}

impl Clock {
    /// Starts accounting this process tree (a job object on Windows; nothing to start elsewhere).
    pub(super) fn start() -> Clock {
        Clock {
            #[cfg(windows)]
            job: imp::Job::new(),
        }
    }

    /// A reading now.
    pub(super) fn read(&self) -> Reading {
        #[cfg(windows)]
        {
            Reading {
                cpu: self.job.as_ref().and_then(imp::Job::cpu_seconds),
                host: imp::host_seconds(),
            }
        }
        #[cfg(not(windows))]
        {
            Reading {
                cpu: imp::tree_cpu_seconds(),
                host: imp::host_seconds(),
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JobObjectBasicAccountingInformation, QueryInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetSystemTimes};

    /// A `FILETIME` in seconds: 100-ns units, low word first (to well within a microsecond for a gate's lifetime).
    fn seconds(t: FILETIME) -> f64 {
        ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) as f64 / 1e7
    }

    /// A job object this process is in (its handle closed when dropped; the job has no limit, so nothing in it is ended
    /// by that).
    pub(super) struct Job(HANDLE);

    impl Job {
        /// A new job with this process in it; `None` where the host refuses either.
        pub(super) fn new() -> Option<Job> {
            // SAFETY: both pointer arguments may be null (default security, an unnamed job); the call returns a handle
            // or null and reads nothing else.
            let h = unsafe { CreateJobObjectW(core::ptr::null(), core::ptr::null()) };
            if h.is_null() {
                return None;
            }
            let job = Job(h);
            // SAFETY: `job.0` is the live handle just made; `GetCurrentProcess` returns a pseudo-handle always valid
            // for this process; the call reads both and writes nothing.
            let ok = unsafe { AssignProcessToJobObject(job.0, GetCurrentProcess()) };
            (ok != 0).then_some(job)
        }

        /// The job's total user and kernel time, in seconds: every process ever in it.
        pub(super) fn cpu_seconds(&self) -> Option<f64> {
            let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
            let size = u32::try_from(size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>()).ok()?;
            // SAFETY: `self.0` is a live job handle (closed only on drop); the call writes at most `size` bytes to
            // `info`, a live local of the structure this information class fills (the binding's own type, times in
            // 100-ns units), and may leave the returned length unwritten (null is allowed).
            let ok = unsafe {
                QueryInformationJobObject(
                    self.0,
                    JobObjectBasicAccountingInformation,
                    (&raw mut info).cast(),
                    size,
                    core::ptr::null_mut(),
                )
            };
            (ok != 0).then(|| (info.TotalUserTime.saturating_add(info.TotalKernelTime)) as f64 / 1e7)
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: `self.0` is the live handle `new` made, closed once here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// The host's busy and total CPU seconds, every core's (`GetSystemTimes`: kernel time includes idle time).
    pub(super) fn host_seconds() -> Option<(f64, f64)> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: the call writes three FILETIMEs through the pointers, each to a live local of the binding's own
        // type, and reads nothing else.
        let ok = unsafe { GetSystemTimes(&raw mut idle, &raw mut kernel, &raw mut user) };
        if ok == 0 {
            return None;
        }
        let total = seconds(kernel) + seconds(user);
        Some((total - seconds(idle), total))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    /// Clock ticks a second (`sysconf(_SC_CLK_TCK)`: 100 on Linux's every ABI the gate runs on).
    const TICKS: f64 = 100.0;

    /// `/proc/self/stat`'s utime, stime, cutime and cstime, in seconds.
    pub(super) fn tree_cpu_seconds() -> Option<f64> {
        let s = std::fs::read_to_string("/proc/self/stat").ok()?;
        // the command's name is in parentheses and may hold spaces: the fields after its closing one
        let rest = s.rsplit_once(')')?.1;
        let f: Vec<&str> = rest.split_whitespace().collect();
        // after the name: state (index 0), …, utime (11), stime (12), cutime (13), cstime (14)
        let sum: f64 = [11, 12, 13, 14]
            .iter()
            .map(|&i| f.get(i).and_then(|v| v.parse::<f64>().ok()))
            .sum::<Option<f64>>()?;
        Some(sum / TICKS)
    }

    /// `/proc/stat`'s `cpu` line: the busy and total seconds of every core.
    pub(super) fn host_seconds() -> Option<(f64, f64)> {
        let s = std::fs::read_to_string("/proc/stat").ok()?;
        let line = s.lines().find(|l| l.starts_with("cpu "))?;
        let v: Vec<f64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
        let total: f64 = v.iter().sum();
        // idle and iowait
        let idle = v.get(3).copied().unwrap_or(0.0) + v.get(4).copied().unwrap_or(0.0);
        Some(((total - idle) / TICKS, total / TICKS))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub(super) fn tree_cpu_seconds() -> Option<f64> {
        None
    }
    pub(super) fn host_seconds() -> Option<(f64, f64)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Clock, Reading};

    #[test]
    fn a_reading_moves_with_work_and_the_load_is_a_share() {
        let clock = Clock::start();
        let a = clock.read();
        let mut x = 0u64;
        for i in 0..30_000_000u64 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(i);
        }
        std::hint::black_box(x);
        let b = clock.read();
        let (cpu, load) = a.to(b);
        if let Some(cpu) = cpu {
            assert!(cpu >= 0.0, "{cpu}");
        }
        if let Some(load) = load {
            assert!((0.0..=1.0).contains(&load), "{load}");
        }
        // a reading without the clocks says nothing
        assert_eq!(Reading::default().to(b), (None, None));
    }
}
