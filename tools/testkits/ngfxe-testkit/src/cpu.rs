// SPDX-License-Identifier: MPL-2.0

//! The host's CPU clocks for the development tools' speed reports and A/Bs (the bench's, the lab's): **this process's
//! CPU time**, the calling thread's, and the thread's cycles — the measure of every A/B they make (on a shared host CPU
//! time is what a run costs; wall time is also what else the host runs). The shipped programs read none of them. And
//! the wall clock since the process first asked ([`since_start`], [`wall_secs`]), for what times by the wall: the
//! bench's desktop executor's compile clock, a recorded world's replay (the lab's, the translator's lockstep trial's).
//!
//! The one module of the crate with `unsafe` (repo-policy.toml `[unsafe]`): the Win32 calls (`GetProcessTimes`,
//! `GetThreadTimes`, `QueryThreadCycleTime`), as `windows-sys` declares them. On Linux the CPU times are read from
//! `/proc/self/schedstat` and `/proc/thread-self/schedstat` (nanoseconds on the CPU) without any, and there is no cycle
//! counter; elsewhere a clock is unavailable (`None`) and a report says so rather than print a number it does not have.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the process and thread CPU clocks the speed reports read

use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The wall clock's time since this process first asked (its first call starts it).
#[must_use]
pub fn since_start() -> Duration {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed()
}

/// [`since_start`] in seconds: the clock a recorded world's replay reads (`ngfxe_xlat_testkit::replay`'s `now`).
#[must_use]
pub fn wall_secs() -> f64 {
    since_start().as_secs_f64()
}

/// This process's CPU time (kernel + user) in nanoseconds, or `None` where the host has no such clock here.
#[must_use]
pub fn process_cpu_ns() -> Option<u64> {
    imp::process_cpu_ns()
}

/// The calling thread's CPU cycles (Windows' `QueryThreadCycleTime`: the cycles it ran, at the reference clock), or
/// `None` where the host has no such counter here — finer than its CPU time (for an in-process A/B).
#[must_use]
pub fn thread_cycles() -> Option<u64> {
    imp::thread_cycles()
}

/// The calling thread's CPU time (kernel + user) in nanoseconds, or `None` where the host has no such clock here — the
/// machine's own thread, without a compiler thread's work (a measurement aid).
#[must_use]
pub fn thread_cpu_ns() -> Option<u64> {
    imp::thread_cpu_ns()
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, GetProcessTimes, GetThreadTimes};
    use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

    /// A `FILETIME` (100-ns units, low word first) in nanoseconds.
    fn ns(t: FILETIME) -> u64 {
        ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)).saturating_mul(100)
    }

    pub(super) fn process_cpu_ns() -> Option<u64> {
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle that needs no closing and is always valid for this
        // process; `GetProcessTimes` writes four FILETIMEs through the pointers, each to a live local of the binding
        // crate's FILETIME (the Win32 layout, two `u32`s), and reads nothing else.
        let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &raw mut c, &raw mut e, &raw mut k, &raw mut u) };
        (ok != 0).then(|| ns(k).saturating_add(ns(u)))
    }

    pub(super) fn thread_cycles() -> Option<u64> {
        let mut c = 0u64;
        // SAFETY: `GetCurrentThread` returns a pseudo-handle always valid for the calling thread; `QueryThreadCycleTime`
        // writes one u64 through the pointer, to a live local, and reads nothing else.
        let ok = unsafe { QueryThreadCycleTime(GetCurrentThread(), &raw mut c) };
        (ok != 0).then_some(c)
    }

    pub(super) fn thread_cpu_ns() -> Option<u64> {
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        // SAFETY: `GetCurrentThread` returns a pseudo-handle that needs no closing and is always valid for the calling
        // thread; `GetThreadTimes` writes four FILETIMEs through the pointers, each to a live local of the binding
        // crate's FILETIME (the Win32 layout, two `u32`s), and reads nothing else.
        let ok = unsafe { GetThreadTimes(GetCurrentThread(), &raw mut c, &raw mut e, &raw mut k, &raw mut u) };
        (ok != 0).then(|| ns(k).saturating_add(ns(u)))
    }
}

#[cfg(target_os = "linux")]
mod imp {
    pub(super) fn thread_cycles() -> Option<u64> {
        None
    }

    /// `/proc/thread-self/schedstat`'s first field: the nanoseconds this thread has run.
    pub(super) fn thread_cpu_ns() -> Option<u64> {
        let s = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
        s.split_whitespace().next()?.parse().ok()
    }

    /// `/proc/self/schedstat`'s first field: the nanoseconds this process's threads have run.
    pub(super) fn process_cpu_ns() -> Option<u64> {
        let s = std::fs::read_to_string("/proc/self/schedstat").ok()?;
        s.split_whitespace().next()?.parse().ok()
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub(super) fn process_cpu_ns() -> Option<u64> {
        None
    }
    pub(super) fn thread_cpu_ns() -> Option<u64> {
        None
    }
    pub(super) fn thread_cycles() -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cpu_clock_moves_with_work() {
        let Some(a) = process_cpu_ns() else { return };
        // some work the optimiser cannot drop
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(i);
        }
        std::hint::black_box(x);
        let b = process_cpu_ns().expect("the clock again");
        assert!(b >= a, "the process CPU clock went back: {a} -> {b}");
    }
}
