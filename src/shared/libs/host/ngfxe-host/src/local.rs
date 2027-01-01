// SPDX-License-Identifier: MPL-2.0

//! The system's calls behind three small services no standard library call gives: the person's own clock, in their time
//! zone ([`now`], [`today`], [`instant`], [`civil`], [`zone`]), a helper process's bounds ([`Bounds`]: how much memory it
//! may take, and its end with the program that started it; [`bound_self`]: the helper's own), and the room on a disk
//! ([`room`]).
//!
//! An `unsafe` module (repo-policy.toml `[unsafe]`): foreign calls with plain values and buffers this module owns.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the local time, a helper process's job, a disk's room

use std::path::Path;
use std::process::Child;
use std::time::SystemTime;

/// A date and a time of day: the year, month, day, hour, minute and second.
pub type Civil = (u16, u8, u8, u8, u8, u8);

/// What the person's clocks show now.
#[must_use]
pub fn now() -> Civil {
    imp::now()
}

/// The bytes this program may still write on the disk the folder `dir` is on. `None` where the system does not say, and on
/// Windows, where nobody asks yet.
#[must_use]
pub fn room(dir: &Path) -> Option<u64> {
    imp::room(dir)
}

/// The person's date now, by their time zone: the year, month and day.
#[must_use]
pub fn today() -> (u16, u8, u8) {
    let (y, m, d, ..) = now();
    (y, m, d)
}

/// What the person's clocks showed at `at`: the other way of [`instant`]. `None` before 1970, and where the system does not say.
#[must_use]
pub fn civil(at: SystemTime) -> Option<Civil> {
    imp::civil(at.duration_since(SystemTime::UNIX_EPOCH).ok()?)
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

/// The person's time zone now: its offset from UTC in minutes east, daylight saving included, and the minutes of
/// daylight saving in it (the offset now less the lesser of 1 January's and 1 July's). Read from the person's own clocks
/// ([`instant`] of their date and time now, against the same date and time in UTC), so both systems answer alike; an
/// offset the system will not give is 0.
#[must_use]
pub fn zone() -> (i32, i32) {
    let off = |t: Civil| -> Option<i64> {
        let wall = crate::clock::unix_of((t.0.into(), t.1.into(), t.2.into(), t.3.into(), t.4.into(), t.5.into()))?;
        let at = instant(t)?.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs();
        Some(wall - i64::try_from(at).ok()?)
    };
    let now = imp::now();
    let Some(now_off) = off(now) else {
        return (0, 0);
    };
    let standard = match (off((now.0, 1, 1, 12, 0, 0)), off((now.0, 7, 1, 12, 0, 0))) {
        (Some(a), Some(b)) => a.min(b),
        _ => now_off,
    };
    let minutes = |s: i64| i32::try_from(s.div_euclid(60)).unwrap_or(0);
    (minutes(now_off), minutes((now_off - standard).max(0)))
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

/// Bounds this process itself, a helper whose starter has no hold on it (an app's process that Android made): it may take
/// `memory` bytes more than it has, and a fault ends it there and then, with no report of the system's. On a system without
/// such calls nothing changes.
pub fn bound_self(memory: usize) {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    imp::bound_self(memory);
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let _ = memory;
}

#[cfg(windows)]
mod imp {
    use std::os::windows::io::AsRawHandle as _;
    use std::path::Path;
    use std::process::Child;
    use std::time::{Duration, SystemTime};

    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, SYSTEMTIME};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    use windows_sys::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
    };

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

    /// 1970 in 100 ns since 1601.
    const UNIX: u64 = 116_444_736_000_000_000;

    fn fields(t: &SYSTEMTIME) -> Civil {
        let b = |v: u16| u8::try_from(v).unwrap_or(0);
        (t.wYear, b(t.wMonth), b(t.wDay), b(t.wHour), b(t.wMinute), b(t.wSecond))
    }

    pub(super) fn room(_dir: &Path) -> Option<u64> {
        None
    }

    pub(super) fn now() -> Civil {
        let mut t = ZERO;
        // SAFETY: the call fills the structure it is given, this function's own.
        unsafe { GetLocalTime(&raw mut t) };
        fields(&t)
    }

    pub(super) fn civil(since_1970: Duration) -> Option<Civil> {
        let ticks = u64::try_from(since_1970.as_micros())
            .ok()?
            .checked_mul(10)?
            .checked_add(UNIX)?;
        let ft = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let (mut utc, mut local) = (ZERO, ZERO);
        // SAFETY: each call reads a structure of this function's and fills another; no time zone given means the
        // system's current one.
        let ok = unsafe {
            FileTimeToSystemTime(&raw const ft, &raw mut utc) != 0
                && SystemTimeToTzSpecificLocalTime(core::ptr::null(), &raw const utc, &raw mut local) != 0
        };
        ok.then(|| fields(&local))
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
        let since_1970 = ticks.checked_sub(UNIX)?;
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
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use super::Civil;

    #[allow(clippy::useless_conversion, reason = "the counts are of 32 or 64 bits by the system")]
    pub(super) fn room(dir: &Path) -> Option<u64> {
        let dir = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
        // SAFETY: the call reads the path, which ends in a zero, and fills the structure, both this function's own; an
        // all-zero `statvfs` is one.
        let s = unsafe {
            let mut s: libc::statvfs = core::mem::zeroed();
            if libc::statvfs(dir.as_ptr(), &raw mut s) != 0 {
                return None;
            }
            s
        };
        u64::from(s.f_bavail).checked_mul(u64::from(s.f_frsize))
    }

    pub(super) fn now() -> Civil {
        // SAFETY: no place is given to fill: the time is only returned.
        local(unsafe { libc::time(core::ptr::null_mut()) }).unwrap_or_default()
    }

    pub(super) fn civil(since_1970: Duration) -> Option<Civil> {
        local(libc::time_t::try_from(since_1970.as_secs()).ok()?)
    }

    fn local(at: libc::time_t) -> Option<Civil> {
        // SAFETY: the call reads and fills values of this function's; an all-zero `tm` is one.
        let t = unsafe {
            let mut t: libc::tm = core::mem::zeroed();
            if libc::localtime_r(&raw const at, &raw mut t).is_null() {
                return None;
            }
            t
        };
        let b = |v: i32| u8::try_from(v).unwrap_or(0);
        let year = u16::try_from(t.tm_year.saturating_add(1900)).unwrap_or(0);
        Some((
            year,
            b(t.tm_mon + 1),
            b(t.tm_mday),
            b(t.tm_hour),
            b(t.tm_min),
            b(t.tm_sec),
        ))
    }

    /// The bytes of data this process has, by its own account (`VmData`).
    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(super) fn data() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let kib = status.lines().find_map(|l| l.strip_prefix("VmData:"))?;
        kib.trim()
            .strip_suffix("kB")?
            .trim()
            .parse::<u64>()
            .ok()?
            .checked_mul(1024)
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    pub(super) fn bound_self(memory: usize) {
        if let Some(most) = data().and_then(|d| libc::rlim_t::try_from(d.checked_add(memory as u64)?).ok()) {
            let l = libc::rlimit {
                rlim_cur: most,
                rlim_max: most,
            };
            // SAFETY: the call reads the structure, this function's own.
            let _ = unsafe { libc::setrlimit(libc::RLIMIT_DATA, &raw const l) };
        }
        for fault in [
            libc::SIGABRT,
            libc::SIGBUS,
            libc::SIGFPE,
            libc::SIGILL,
            libc::SIGSEGV,
            libc::SIGTRAP,
        ] {
            // SAFETY: the system's own way with the signal, which ends the process; no handler of this program's.
            let _ = unsafe { libc::signal(fault, libc::SIG_DFL) };
        }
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

    /// The disk of a folder that is there has some room, as Unix says; of none it says nothing.
    #[test]
    fn a_disk_says_its_room() {
        let here = room(&std::env::temp_dir());
        assert_eq!(here.is_some_and(|free| free > 0), cfg!(unix), "{here:?}");
        assert_eq!(room(Path::new("no such folder/in no such folder")), None);
    }

    /// The person's zone is within −12:00 and +14:00, and its daylight saving within 0 and 2 hours.
    #[test]
    fn the_persons_zone_is_one_of_the_world_s() {
        let (off, dst) = zone();
        assert!((-12 * 60..=14 * 60).contains(&off), "{off}");
        assert!((0..=120).contains(&dst), "{dst}");
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn a_process_knows_how_much_data_it_has() {
        let has = imp::data().expect("the system says");
        assert!(has > 0 && has.is_multiple_of(1024), "{has}");
    }

    #[test]
    fn a_time_of_the_persons_clocks_is_within_a_day_of_the_same_in_utc() {
        let t = (2004, 12, 7, 18, 3, 9);
        let at = instant(t).expect("a date");
        let unix = at.duration_since(SystemTime::UNIX_EPOCH).expect("after 1970").as_secs();
        let utc = u64::try_from(crate::clock::unix_of((2004, 12, 7, 18, 3, 9)).expect("a date")).expect("after 1970");
        assert!(unix.abs_diff(utc) <= 14 * 3600, "{unix} and {utc}");
        assert_eq!(unix % 60, utc % 60);
        assert_eq!(civil(at), Some(t), "and back");
        assert_eq!(civil(SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(1)), None);
        for none in [(1969, 1, 1, 0, 0, 0), (2004, 13, 1, 0, 0, 0), (2004, 1, 1, 24, 0, 0)] {
            assert_eq!(instant(none), None);
        }
        assert!(today().0 >= 2024);
    }
}
