// SPDX-License-Identifier: MPL-2.0

//! The host's load as a thread meets it: the share of a core a thread gets now ([`core_share`]), which the npm check
//! stretches the web tests' time limits by. A thread's CPU time is the testkit's clock
//! (`ngfxe_testkit::cpu::thread_cpu_ns`: Windows' `GetThreadTimes`, Linux's `/proc/thread-self/schedstat`).

use std::time::{Duration, Instant};

/// The share of a core this thread gets on the host now (0 to 1): a busy loop for `window`, the thread's CPU time over
/// the wall-clock time it took. Near 1 on a host with a core to spare; about 0.1 where ten threads wait for each core.
/// `None` where the host does not say a thread's time.
pub(crate) fn core_share(window: Duration) -> Option<f64> {
    let t0 = Instant::now();
    let c0 = ngfxe_testkit::cpu::thread_cpu_ns()?;
    let mut x = 0_u64;
    while t0.elapsed() < window {
        for i in 0..10_000_u64 {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(i);
        }
        std::hint::black_box(x);
    }
    let wall = t0.elapsed().as_secs_f64();
    let cpu = Duration::from_nanos(ngfxe_testkit::cpu::thread_cpu_ns()?.saturating_sub(c0)).as_secs_f64();
    (wall > 0.0).then(|| (cpu / wall).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    /// A thread's share of a core is a share, where the host says a thread's time (Windows, Linux).
    #[test]
    fn a_threads_share_of_a_core_is_a_share() {
        let share = super::core_share(std::time::Duration::from_millis(300));
        assert_eq!(share.is_some(), cfg!(any(windows, target_os = "linux")), "{share:?}");
        if let Some(s) = share {
            assert!((0.0..=1.0).contains(&s), "{s}");
        }
    }
}
