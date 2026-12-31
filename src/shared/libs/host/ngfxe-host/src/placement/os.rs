// SPDX-License-Identifier: MPL-2.0

//! The host's thread calls behind [`super::Placement`]: the topology read, a thread held to CPUs, its ideal processor,
//! its priority or QoS class, and what it had before given back.
//!
//! - Windows (kernel32, as `windows-sys` declares it): CPU sets (`SetThreadSelectedCpuSets`, inside the process's
//!   affinity mask), group affinity and the ideal processor; the topology from `GetSystemCpuSetInformation` (cores,
//!   last-level caches, efficiency classes, the sets reserved for another process); how long the processors idled
//!   (`GetSystemTimes`).
//! - Linux: `sched_setaffinity`; the topology from sysfs (`thread_siblings_list`, the last-level cache's
//!   `shared_cpu_list`, `cpu_capacity` or the hybrid PMUs' CPU lists); how long they idled from `/proc/stat`.
//! - macOS, with no hard affinity and no SMT on Apple silicon: pthread QoS classes and Mach affinity tags (as `libc`
//!   declares them).
//!
//! A call acts on the calling thread (`None`) or on a thread by the handle it left ([`current`]); a host that does not
//! have a call refuses it harmlessly: the caller then says so and the thread runs where the system puts it.
//!
//! The crate's other `unsafe` module (repo-policy.toml `[unsafe]`): foreign calls with plain values, buffers this
//! module owns, and thread handles it duplicated and closes.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the host's thread placement calls

/// Which thread a role call is for (macOS' QoS classes and affinity tags).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// The machine's thread.
    Machine,
    /// A compiler thread, the `k`-th placed.
    Compiler(usize),
}

/// A thread's priority ([`priority`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Priority {
    /// The default.
    Normal,
    /// One above (the machine's, with the policy's `prio`).
    AboveNormal,
    /// Windows' time-critical (the audio callback's).
    TimeCritical,
}

pub(super) use imp::{Before, Thread, current, here, hold, idle, prefer, priority, release, role, topology};

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, FILETIME, HANDLE};
    use windows_sys::Win32::System::Kernel::PROCESSOR_NUMBER;
    use windows_sys::Win32::System::SystemInformation::{GROUP_AFFINITY, GetSystemCpuSetInformation};
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentProcessorNumberEx, GetCurrentThread, GetSystemTimes, GetThreadGroupAffinity,
        SetThreadGroupAffinity, SetThreadIdealProcessorEx, SetThreadPriority, SetThreadSelectedCpuSets,
        THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_NORMAL, THREAD_PRIORITY_TIME_CRITICAL,
    };

    use super::super::{How, Topology, cpu_sets};
    use super::{Priority, Role};

    /// A thread's own handle (duplicated from its pseudo-handle by the thread itself), closed when dropped.
    #[derive(Debug)]
    pub(in super::super) struct Thread(HANDLE);

    // SAFETY: a thread handle is a reference to a kernel object, usable from any thread of the process; this one is
    // owned (duplicated for it, closed once, by `Drop`), never aliased mutably.
    unsafe impl Send for Thread {}

    impl Drop for Thread {
        fn drop(&mut self) {
            // SAFETY: the handle was duplicated for this value and is closed only here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// What a thread had before it was placed: its ideal processor, its group affinity (where held hard).
    #[derive(Clone, Copy, Default)]
    pub(in super::super) struct Before {
        ideal: Option<PROCESSOR_NUMBER>,
        affinity: Option<GROUP_AFFINITY>,
    }

    impl Before {
        /// The ideal processor the system had given the thread (its group, its number), once placed.
        pub(in super::super) fn ideal(&self) -> Option<(u16, u32)> {
            self.ideal.map(|n| (n.Group, u32::from(n.Number)))
        }
    }

    // the binding crate's structures have no Debug: the ideal processor and the affinity as (group, number or mask)
    impl core::fmt::Debug for Before {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            f.debug_struct("Before")
                .field("ideal", &self.ideal())
                .field("affinity", &self.affinity.map(|a| (a.Group, a.Mask)))
                .finish()
        }
    }

    /// The calling thread's own handle (`None` if the host would not duplicate it).
    pub(in super::super) fn current() -> Option<Thread> {
        let mut h: HANDLE = core::ptr::null_mut();
        // SAFETY: the pseudo-handles of this process and thread; `h` a valid out pointer; the new handle is owned by the
        // `Thread` returned.
        let ok = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                GetCurrentThread(),
                GetCurrentProcess(),
                &raw mut h,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        };
        (ok != 0 && !h.is_null()).then_some(Thread(h))
    }

    /// How long the computer's processors have idled since it started, in seconds of all of them (`GetSystemTimes`).
    pub(in super::super) fn idle(_: &[u32]) -> Option<f64> {
        let mut t = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        // SAFETY: a valid out pointer for the one time wanted; the two others may be null.
        let ok = unsafe { GetSystemTimes(&raw mut t, core::ptr::null_mut(), core::ptr::null_mut()) };
        // in units of 100 ns
        (ok != 0).then(|| (f64::from(t.dwHighDateTime) * 4_294_967_296.0 + f64::from(t.dwLowDateTime)) / 1e7)
    }

    /// `t`'s handle, or the calling thread's pseudo-handle.
    fn handle(t: Option<&Thread>) -> HANDLE {
        // SAFETY: no arguments; the pseudo-handle is always valid on the calling thread.
        t.map_or_else(|| unsafe { GetCurrentThread() }, |t| t.0)
    }

    /// The host's CPU sets (`GetSystemCpuSetInformation`), allowed where the calling thread's group affinity lets it
    /// run and no other process holds the set for its own use.
    pub(in super::super) fn topology() -> Option<Topology> {
        let mut len = 0u32;
        // SAFETY: a null buffer of length 0 asks for the length only (the call fails with the needed size in `len`);
        // the process handle is the pseudo-handle, valid for this process's life.
        let _ = unsafe { GetSystemCpuSetInformation(core::ptr::null_mut(), 0, &raw mut len, GetCurrentProcess(), 0) };
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        let mut got = 0u32;
        // SAFETY: `buf` holds at least `len` bytes, 8-aligned, owned here; `got` a valid out pointer.
        let ok =
            unsafe { GetSystemCpuSetInformation(buf.as_mut_ptr().cast(), len, &raw mut got, GetCurrentProcess(), 0) };
        if ok == 0 {
            return None;
        }
        let bytes: Vec<u8> = buf.iter().flat_map(|w| w.to_le_bytes()).take(got as usize).collect();
        let mut ga = GROUP_AFFINITY::default();
        // SAFETY: the pseudo-handle of the calling thread; `ga` a valid out pointer.
        let aff = unsafe { GetThreadGroupAffinity(GetCurrentThread(), &raw mut ga) } != 0;
        let t = cpu_sets(&bytes, aff.then_some((ga.Group, ga.Mask)));
        (!t.cpus.is_empty()).then_some(t)
    }

    /// The CPU the calling thread runs on.
    pub(in super::super) fn here(t: &Topology) -> Option<usize> {
        let mut n = PROCESSOR_NUMBER::default();
        // SAFETY: `n` a valid out pointer; the call cannot fail.
        unsafe { GetCurrentProcessorNumberEx(&raw mut n) };
        t.cpus
            .iter()
            .position(|c| c.group == n.Group && c.number == u32::from(n.Number))
    }

    /// Thread `t` held to `cpus` (one group's): CPU sets, or hard affinity (its affinity before kept in `before`, the
    /// first time); the ideal processor alone holds nothing.
    pub(in super::super) fn hold(
        t: Option<&Thread>,
        topo: &Topology,
        cpus: &[usize],
        how: How,
        before: &mut Before,
    ) -> bool {
        let Some(group) = cpus.first().map(|&i| topo.cpus[i].group) else {
            return false;
        };
        let h = handle(t);
        match how {
            // nothing held, as `place` decides before it asks
            How::Ideal => true,
            How::Sets => {
                let ids: Vec<u32> = cpus.iter().map(|&i| topo.cpus[i].id).collect();
                let Ok(n) = u32::try_from(ids.len()) else { return false };
                // SAFETY: a thread handle this module owns, or the caller's pseudo-handle; `ids` holds `n` ids, read
                // during the call only.
                unsafe { SetThreadSelectedCpuSets(h, ids.as_ptr(), n) != 0 }
            }
            How::Hard => {
                let mut mask = 0usize;
                for &i in cpus {
                    let c = topo.cpus[i];
                    if c.group == group && c.number < usize::BITS {
                        mask |= 1 << c.number;
                    }
                }
                let ga = GROUP_AFFINITY {
                    Mask: mask,
                    Group: group,
                    Reserved: [0; 3],
                };
                let mut was = GROUP_AFFINITY::default();
                // SAFETY: a thread handle this module owns, or the caller's pseudo-handle; `ga` read and `was` written
                // during the call only.
                let ok = unsafe { SetThreadGroupAffinity(h, &raw const ga, &raw mut was) != 0 };
                if ok && before.affinity.is_none() {
                    before.affinity = Some(was);
                }
                ok
            }
        }
    }

    /// Thread `t`'s ideal processor `cpu` (the one before kept in `before`, the first time).
    pub(in super::super) fn prefer(t: Option<&Thread>, topo: &Topology, cpu: usize, before: &mut Before) -> bool {
        let c = topo.cpus[cpu];
        let Ok(number) = u8::try_from(c.number) else {
            return false;
        };
        let n = PROCESSOR_NUMBER {
            Group: c.group,
            Number: number,
            Reserved: 0,
        };
        let mut was = PROCESSOR_NUMBER::default();
        // SAFETY: a thread handle this module owns, or the caller's pseudo-handle; `n` read and `was` written during
        // the call only.
        let ok = unsafe { SetThreadIdealProcessorEx(handle(t), &raw const n, &raw mut was) != 0 };
        if ok && before.ideal.is_none() {
            before.ideal = Some(was);
        }
        ok
    }

    /// Thread `t` given back what it had: its CPU sets cleared, its affinity and ideal processor as before.
    pub(in super::super) fn release(t: Option<&Thread>, before: &Before) -> bool {
        let h = handle(t);
        // SAFETY: a thread handle this module owns, or the caller's pseudo-handle; no ids (the selection cleared).
        let mut ok = unsafe { SetThreadSelectedCpuSets(h, core::ptr::null(), 0) != 0 };
        if let Some(a) = &before.affinity {
            // SAFETY: as above; `a` read during the call only; no previous wanted.
            ok &= unsafe { SetThreadGroupAffinity(h, a, core::ptr::null_mut()) != 0 };
        }
        if let Some(n) = &before.ideal {
            // SAFETY: as above; `n` read during the call only; no previous wanted.
            ok &= unsafe { SetThreadIdealProcessorEx(h, n, core::ptr::null_mut()) != 0 };
        }
        ok
    }

    /// Nothing on Windows (its threads have no QoS class to ask for here).
    pub(in super::super) fn role(_: Role) {}

    /// Thread `t`'s priority.
    pub(in super::super) fn priority(t: Option<&Thread>, p: Priority) -> bool {
        let level = match p {
            Priority::Normal => THREAD_PRIORITY_NORMAL,
            Priority::AboveNormal => THREAD_PRIORITY_ABOVE_NORMAL,
            Priority::TimeCritical => THREAD_PRIORITY_TIME_CRITICAL,
        };
        // SAFETY: a thread handle this module owns, or the caller's pseudo-handle.
        unsafe { SetThreadPriority(handle(t), level) != 0 }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_thread_held_and_given_back_runs_where_it_was_let() {
            let t = topology().expect("Windows 10 and later give CPU sets");
            assert!(t.cpus.iter().any(|c| c.allowed));
            let i = here(&t).expect("the calling thread runs on one of them");
            let me = current().expect("a thread's own handle");
            let mut before = Before::default();
            assert!(hold(Some(&me), &t, &[i], How::Sets, &mut before));
            assert!(prefer(Some(&me), &t, i, &mut before));
            assert_eq!(here(&t), Some(i), "held to the one CPU it runs on");
            assert!(release(Some(&me), &before));
            assert!(priority(None, Priority::Normal));
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod imp {
    use std::cell::OnceCell;

    use libc::{CPU_ISSET, CPU_SET, cpu_set_t, gettid, pid_t, sched_getaffinity, sched_getcpu, sched_setaffinity};

    use super::super::{Cpu, How, Topology, cpu_list};
    use super::{Priority, Role};

    /// The CPUs a `cpu_set_t` holds: 1,024 with glibc and musl (and bionic on a 64-bit host).
    const SET_BITS: usize = 8 * size_of::<cpu_set_t>();

    /// An empty CPU set (`CPU_ZERO`'s).
    fn empty() -> cpu_set_t {
        // SAFETY: a `cpu_set_t` is an array of plain integers: all zeros is the empty set.
        unsafe { core::mem::zeroed() }
    }

    /// Whether CPU `n` is in `set` (one past the set's size is not).
    fn has(set: &cpu_set_t, n: usize) -> bool {
        // SAFETY: `n` inside the set, the word CPU_ISSET reads.
        n < SET_BITS && unsafe { CPU_ISSET(n, set) }
    }

    /// A thread by its id (`sched_setaffinity` takes one; 0 the calling thread).
    #[derive(Debug)]
    pub(in super::super) struct Thread(pid_t);

    /// What a thread had before it was placed: its affinity.
    #[derive(Clone, Copy, Debug, Default)]
    pub(in super::super) struct Before {
        affinity: Option<cpu_set_t>,
    }

    impl Before {
        /// Linux has no ideal processor.
        pub(in super::super) fn ideal(&self) -> Option<(u16, u32)> {
            None
        }
    }

    /// The calling thread's id.
    pub(in super::super) fn current() -> Option<Thread> {
        // SAFETY: no arguments; cannot fail.
        Some(Thread(unsafe { gettid() }))
    }

    fn tid(t: Option<&Thread>) -> pid_t {
        t.map_or(0, |t| t.0)
    }

    thread_local! {
        /// The affinity the calling thread had before it was ever held ([`own`]).
        static OWN: OnceCell<Option<cpu_set_t>> = const { OnceCell::new() };
    }

    /// The calling thread's affinity as it was before the first hold on it. An app's machine thread runs one session
    /// after the other, each with a placement of its own: read anew, the later ones would find the cores the first had
    /// taken for the machine, and split those again.
    fn own() -> Option<cpu_set_t> {
        OWN.with(|own| {
            *own.get_or_init(|| {
                let mut set = empty();
                // SAFETY: `set` is a whole `cpu_set_t`, written during the call only; pid 0 is the calling thread.
                (unsafe { sched_getaffinity(0, size_of::<cpu_set_t>(), &raw mut set) } == 0).then_some(set)
            })
        })
    }

    fn read(path: &str) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    /// How long the processors of `cpus` have idled since the computer started, in seconds of all of them: the fourth
    /// and the fifth number of their lines in `/proc/stat`, in hundredths of a second. None where the system does not
    /// let a program read it (Android).
    pub(in super::super) fn idle(cpus: &[u32]) -> Option<f64> {
        let of = |line: &str| {
            let mut words = line.strip_prefix("cpu")?.split_ascii_whitespace();
            cpus.contains(&words.next()?.parse().ok()?).then_some(())?;
            let idle: f64 = words.skip(3).take(2).filter_map(|w| w.parse::<f64>().ok()).sum();
            Some(idle / 100.0)
        };
        let idle: Vec<f64> = read("/proc/stat")?.lines().filter_map(of).collect();
        (!idle.is_empty()).then(|| idle.iter().sum())
    }

    fn cpu_file(n: u32, rest: &str) -> Option<String> {
        read(&format!("/sys/devices/system/cpu/cpu{n}/{rest}"))
    }

    /// The online CPUs from sysfs, allowed by the calling thread's affinity before any hold ([`own`]): a core named by
    /// its first sibling, a last-level cache by the first CPU sharing the highest-level cache, the class by
    /// `cpu_capacity`'s rank or the hybrid PMUs' lists (`cpu_core` faster than `cpu_atom`).
    pub(in super::super) fn topology() -> Option<Topology> {
        let online = cpu_list(&read("/sys/devices/system/cpu/online")?)?;
        let own = own();
        let fast: Option<Vec<u32>> = read("/sys/devices/cpu_core/cpus").and_then(|s| cpu_list(&s));
        let mut caps: Vec<(u32, u32)> = Vec::new();
        let mut cpus = Vec::new();
        for n in online {
            let core = cpu_file(n, "topology/thread_siblings_list")
                .and_then(|s| cpu_list(&s))
                .and_then(|v| v.into_iter().min())
                .unwrap_or(n);
            let mut llc = (0, n);
            for k in 0..10 {
                let Some(level) = cpu_file(n, &format!("cache/index{k}/level")).and_then(|s| s.trim().parse().ok())
                else {
                    break;
                };
                if let Some(first) = cpu_file(n, &format!("cache/index{k}/shared_cpu_list"))
                    .and_then(|s| cpu_list(&s))
                    .and_then(|v| v.into_iter().min())
                    && level >= llc.0
                {
                    llc = (level, first);
                }
            }
            if let Some(c) = cpu_file(n, "cpu_capacity").and_then(|s| s.trim().parse().ok()) {
                caps.push((n, c));
            }
            let mine = own.as_ref().is_none_or(|set| has(set, n as usize));
            cpus.push(Cpu {
                id: n,
                group: 0,
                number: n,
                core,
                llc: llc.1,
                class: u8::from(fast.as_ref().is_some_and(|f| f.contains(&n))),
                allowed: mine,
            });
        }
        if caps.len() == cpus.len() {
            let mut levels: Vec<u32> = caps.iter().map(|&(_, c)| c).collect();
            levels.sort_unstable();
            levels.dedup();
            for (c, &(_, cap)) in cpus.iter_mut().zip(&caps) {
                c.class = u8::try_from(levels.iter().position(|&l| l == cap).unwrap_or(0)).unwrap_or(u8::MAX);
            }
        }
        (!cpus.is_empty()).then_some(Topology { cpus })
    }

    /// The CPU the calling thread runs on.
    pub(in super::super) fn here(t: &Topology) -> Option<usize> {
        // SAFETY: no arguments; -1 on failure.
        let n = unsafe { sched_getcpu() };
        let n = u32::try_from(n).ok()?;
        t.cpus.iter().position(|c| c.number == n)
    }

    /// Thread `t`'s affinity `cpus` (Linux has one kind; its affinity before kept in `before`, the first time).
    pub(in super::super) fn hold(
        t: Option<&Thread>,
        topo: &Topology,
        cpus: &[usize],
        _: How,
        before: &mut Before,
    ) -> bool {
        if before.affinity.is_none() {
            let mut was = empty();
            // SAFETY: `was` is a whole `cpu_set_t`, written during the call only.
            if unsafe { sched_getaffinity(tid(t), size_of::<cpu_set_t>(), &raw mut was) } == 0 {
                before.affinity = Some(was);
            }
        }
        let mut set = empty();
        for &i in cpus {
            let n = topo.cpus[i].number as usize;
            if n < SET_BITS {
                // SAFETY: `n` inside the set, the word CPU_SET writes.
                unsafe { CPU_SET(n, &mut set) };
            }
        }
        // SAFETY: `set` is a whole `cpu_set_t`, read during the call only.
        unsafe { sched_setaffinity(tid(t), size_of::<cpu_set_t>(), &raw const set) == 0 }
    }

    /// Linux has no ideal processor.
    pub(in super::super) fn prefer(_: Option<&Thread>, _: &Topology, _: usize, _: &mut Before) -> bool {
        true
    }

    /// Thread `t`'s affinity as it was.
    pub(in super::super) fn release(t: Option<&Thread>, before: &Before) -> bool {
        let Some(was) = &before.affinity else { return true };
        // SAFETY: `was` is a whole `cpu_set_t`, read during the call only.
        unsafe { sched_setaffinity(tid(t), size_of::<cpu_set_t>(), was) == 0 }
    }

    /// Nothing on Linux.
    pub(in super::super) fn role(_: Role) {}

    /// Only the default on Linux (a higher priority, a real-time thread, needs a privilege or a portal).
    pub(in super::super) fn priority(_: Option<&Thread>, p: Priority) -> bool {
        p == Priority::Normal
    }
}

/// The hosts with no topology to place by: macOS (its threads' classes instead, [`role`]) and the rest (the web, the
/// BSDs). [`topology`] is `None` here, so `Placement::machine` stops before it places a thread: nothing past
/// [`current`] and [`topology`] is reached, and the rest exists only so the caller compiles.
#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
mod imp {
    use super::super::{How, Topology};
    use super::{Priority, Role};

    /// No handle: macOS places a thread by its own class ([`role`]).
    #[derive(Debug)]
    pub(in super::super) struct Thread;

    /// Nothing to give back.
    #[derive(Clone, Copy, Debug, Default)]
    pub(in super::super) struct Before {}

    impl Before {
        /// No ideal processor here.
        pub(in super::super) fn ideal(&self) -> Option<(u16, u32)> {
            None
        }
    }

    pub(in super::super) fn current() -> Option<Thread> {
        None
    }

    /// No topology here: macOS has no affinity to hold a thread to ([`role`] asks for its class instead).
    pub(in super::super) fn topology() -> Option<Topology> {
        None
    }

    /// Not asked for here.
    pub(in super::super) fn idle(_: &[u32]) -> Option<f64> {
        None
    }

    pub(in super::super) fn here(_: &Topology) -> Option<usize> {
        None
    }

    pub(in super::super) fn hold(_: Option<&Thread>, _: &Topology, _: &[usize], _: How, _: &mut Before) -> bool {
        false
    }

    pub(in super::super) fn prefer(_: Option<&Thread>, _: &Topology, _: usize, _: &mut Before) -> bool {
        false
    }

    pub(in super::super) fn release(_: Option<&Thread>, _: &Before) -> bool {
        false
    }

    /// Nothing on a host that is neither macOS nor one with a topology.
    #[cfg(not(target_vendor = "apple"))]
    pub(in super::super) fn role(_: Role) {}

    /// The calling thread's QoS class (the machine's user-interactive, a compiler's user-initiated: performance cores
    /// first) and its affinity tag (the machine 1, the `k`-th compiler 2 + `k`: distinct L2 caches where the kernel
    /// honours tags, on Intel Macs; Apple silicon refuses them harmlessly).
    #[cfg(target_vendor = "apple")]
    pub(in super::super) fn role(r: Role) {
        use libc::qos_class_t::{QOS_CLASS_USER_INITIATED, QOS_CLASS_USER_INTERACTIVE};
        use libc::{
            THREAD_AFFINITY_POLICY, THREAD_AFFINITY_POLICY_COUNT, pthread_mach_thread_np, pthread_self,
            pthread_set_qos_class_self_np, thread_policy_set,
        };

        let (class, mut tag) = match r {
            Role::Machine => (QOS_CLASS_USER_INTERACTIVE, 1i32),
            Role::Compiler(k) => (
                QOS_CLASS_USER_INITIATED,
                2i32.saturating_add(i32::try_from(k).unwrap_or(i32::MAX - 2)),
            ),
        };
        // SAFETY: plain values; acts on the calling thread.
        let _ = unsafe { pthread_set_qos_class_self_np(class, 0) };
        // SAFETY: the calling thread's own port (not a new reference: nothing to release); `tag` one integer (the
        // policy's one field), read during the call only.
        let _ = unsafe {
            thread_policy_set(
                pthread_mach_thread_np(pthread_self()),
                THREAD_AFFINITY_POLICY.cast_unsigned(),
                &raw mut tag,
                THREAD_AFFINITY_POLICY_COUNT,
            )
        };
    }

    /// Only the default: on macOS the QoS class says it ([`role`]), and Core Audio's threads are already real-time.
    pub(in super::super) fn priority(_: Option<&Thread>, p: Priority) -> bool {
        p == Priority::Normal
    }
}
