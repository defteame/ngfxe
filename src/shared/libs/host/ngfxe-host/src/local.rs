// SPDX-License-Identifier: MPL-2.0

//! The system's calls behind two small services no standard library call gives: the person's own clock, in their time
//! zone ([`today`], [`instant`]), and a helper process's bounds ([`Bounds`]: how much memory it may take, and its end with
//! the program that started it).
//!
//! An `unsafe` module (repo-policy.toml `[unsafe]`): foreign calls with plain values and buffers this module owns.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the local time and a helper process's job

use std::process::Child;
use std::time::SystemTime;

/// A date and a time of day: the year, month, day, hour, minute and second.
pub type Civil = (u16, u8, u8, u8, u8, u8);

/// The person's date now, by their time zone: the year, month and day.
#[must_use]
pub fn today() -> (u16, u8, u8) {
    let (y, m, d, ..) = imp::now();
    (y, m, d)
}

/// The moment the person's clocks show `t`; `None` where no clock of theirs does (a date that is none, or one the system
/// does not take).
#[must_use]
pub fn instant(t: Civil) -> Option<SystemTime> {
    let real = (1970..=9999).contains(&t.0)
        && (1..=12).contains(&t.1)
        && (1..=31).contains(&t.2)
        && t.3 < 24
        && t.4 < 60
        && t.5 < 60;
    if real { imp::instant(t) } else { None }
}

/// A helper process bound: it may take `memory` bytes at most, and it ends with the program that started it, however that
/// ends. Kept while the process is wanted. On a system without such a call the process runs unbound, and ends when its
/// input does.
#[derive(Debug)]
pub struct Bounds {
    #[cfg(windows)]
    _job: Option<imp::Job>,
}

impl Bounds {
    /// Bounds `child`, just started.
    #[must_use]
    pub fn of(child: &Child, memory: usize) -> Bounds {
        #[cfg(not(windows))]
        let _ = (child, memory);
        Bounds {
            #[cfg(windows)]
            _job: imp::Job::around(child, memory),
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::io::AsRawHandle as _;
    use std::process::Child;
    use std::time::{Duration, SystemTime};

    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, SYSTEMTIME};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    use windows_sys::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};

    use super::Civil;

    const ZERO: SYSTEMTIME = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };

    pub(super) fn now() -> Civil {
        let mut t = ZERO;
        // SAFETY: the call fills the structure it is given, this function's own.
        unsafe { GetLocalTime(&raw mut t) };
        let b = |v: u16| u8::try_from(v).unwrap_or(0);
        (t.wYear, b(t.wMonth), b(t.wDay), b(t.wHour), b(t.wMinute), b(t.wSecond))
    }

    pub(super) fn instant((y, mo, d, h, mi, s): Civil) -> Option<SystemTime> {
        let local = SYSTEMTIME {
            wYear: y,
            wMonth: mo.into(),
            wDay: d.into(),
            wHour: h.into(),
            wMinute: mi.into(),
            wSecond: s.into(),
            ..ZERO
        };
        let mut utc = ZERO;
        let mut ft = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        // SAFETY: each call reads a structure of this function's and fills another; no time zone given means the
        // system's current one.
        let ok = unsafe {
            TzSpecificLocalTimeToSystemTime(core::ptr::null(), &raw const local, &raw mut utc) != 0
                && SystemTimeToFileTime(&raw const utc, &raw mut ft) != 0
        };
        // 100 ns since 1601
        let ticks = u64::from(ft.dwHighDateTime) << 32 | u64::from(ft.dwLowDateTime);
        let since_1970 = ticks.checked_sub(116_444_736_000_000_000)?;
        ok.then(|| SystemTime::UNIX_EPOCH + Duration::from_micros(since_1970 / 10))
    }

    /// A job object holding one process, closed with this value.
    #[derive(Debug)]
    pub(super) struct Job(HANDLE);

    // SAFETY: a job's handle is a reference to a kernel object, usable from any thread; this one is owned and closed once.
    unsafe impl Send for Job {}

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle was made for this value and is closed only here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    impl Job {
        /// `child` in a job of its own, `memory` bytes at most, ended when the job is closed; `None` where the system
        /// refused.
        pub(super) fn around(child: &Child, memory: usize) -> Option<Job> {
            // SAFETY: no attributes and no name: a job of this process's own.
            let h = unsafe { CreateJobObjectW(core::ptr::null(), core::ptr::null()) };
            if h.is_null() {
                return None;
            }
            let job = Job(h);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags =
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            limits.ProcessMemoryLimit = memory;
            let len = u32::try_from(size_of_val(&limits)).ok()?;
            // SAFETY: the job and the child's handle are open, and the limits are this function's, of the length given.
            let ok = unsafe {
                SetInformationJobObject(h, JobObjectExtendedLimitInformation, (&raw const limits).cast(), len) != 0
                    && AssignProcessToJobObject(h, child.as_raw_handle()) != 0
            };
            ok.then_some(job)
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::time::{Duration, SystemTime};

    use super::Civil;

    pub(super) fn now() -> Civil {
        // SAFETY: the calls read and fill values of this function's; an all-zero `tm` is one.
        let t = unsafe {
            let at = libc::time(core::ptr::null_mut());
            let mut t: libc::tm = core::mem::zeroed();
            libc::localtime_r(&raw const at, &raw mut t);
            t
        };
        let b = |v: i32| u8::try_from(v).unwrap_or(0);
        let year = u16::try_from(t.tm_year.saturating_add(1900)).unwrap_or(0);
        (
            year,
            b(t.tm_mon + 1),
            b(t.tm_mday),
            b(t.tm_hour),
            b(t.tm_min),
            b(t.tm_sec),
        )
    }

    pub(super) fn instant((y, mo, d, h, mi, s): Civil) -> Option<SystemTime> {
        // SAFETY: `mktime` reads and normalises the structure, this function's own; an all-zero `tm` is one.
        let at = unsafe {
            let mut t: libc::tm = core::mem::zeroed();
            t.tm_year = i32::from(y) - 1900;
            t.tm_mon = i32::from(mo) - 1;
            t.tm_mday = d.into();
            t.tm_hour = h.into();
            t.tm_min = mi.into();
            t.tm_sec = s.into();
            t.tm_isdst = -1;
            libc::mktime(&raw mut t)
        };
        u64::try_from(at)
            .ok()
            .map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_of_the_persons_clocks_is_within_a_day_of_the_same_in_utc() {
        let t = (2004, 12, 7, 18, 3, 9);
        let at = instant(t).expect("a date");
        let unix = at.duration_since(SystemTime::UNIX_EPOCH).expect("after 1970").as_secs();
        let utc = u64::try_from(crate::clock::unix_of((2004, 12, 7, 18, 3, 9)).expect("a date")).expect("after 1970");
        assert!(unix.abs_diff(utc) <= 14 * 3600, "{unix} and {utc}");
        assert_eq!(unix % 60, utc % 60);
        for none in [(1969, 1, 1, 0, 0, 0), (2004, 13, 1, 0, 0, 0), (2004, 1, 1, 24, 0, 0)] {
            assert_eq!(instant(none), None);
        }
        assert!(today().0 >= 2024);
    }
}
