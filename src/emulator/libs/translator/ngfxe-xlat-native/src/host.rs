// SPDX-License-Identifier: MPL-2.0

//! **How new code reaches the processor's other cores**, asked of the host before the first block.
//!
//! An ARM core may go on running what it fetched before another core wrote new code there. So the thread that made a
//! block has the others take it up before it hands the block over. macOS and Windows do that as part of making memory
//! executable. Linux (Android's too) has a call for it, `membarrier`, in a fast kind from version 4.16 on and a slow
//! one before; `cranelift-jit` makes that call for each block and panics where the host has neither. This module asks
//! first which there is, so such a host leaves the interpreter and a reason instead. x86-64 needs none.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: Linux's `membarrier` asked which of its kinds the kernel has

/// What a block's making costs beside its compile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Barrier {
    /// Nothing the translator sees: the processor or the system does it.
    #[cfg_attr(
        all(target_arch = "aarch64", any(target_os = "linux", target_os = "android")),
        allow(dead_code, reason = "Linux on ARM always has one of the two below")
    )]
    None,
    /// Linux on ARM, a kernel from 4.16 on: a call that reaches the cores this process runs on.
    #[cfg_attr(
        not(all(target_arch = "aarch64", any(target_os = "linux", target_os = "android"))),
        allow(dead_code, reason = "the other hosts are not asked")
    )]
    Fast,
    /// Linux on ARM, an older kernel: a call that waits for every core of the system, 16 to 24 ms where measured.
    #[cfg_attr(
        not(all(target_arch = "aarch64", any(target_os = "linux", target_os = "android"))),
        allow(dead_code, reason = "the other hosts are not asked")
    )]
    Slow,
}

impl Barrier {
    /// The report's words, where there is something to say.
    pub(crate) const fn words(self) -> Option<&'static str> {
        match self {
            Barrier::None => None,
            Barrier::Fast => Some("the fast barrier for new code"),
            Barrier::Slow => Some("the slow barrier for new code (a kernel before 4.16): each block comes later"),
        }
    }
}

/// The barrier this host has.
///
/// # Errors
/// It has none: the translator cannot run here.
pub(crate) fn barrier() -> Result<Barrier, String> {
    #[cfg(all(target_arch = "aarch64", any(target_os = "linux", target_os = "android")))]
    return {
        // SAFETY: the query takes no pointer and changes nothing
        let kinds = unsafe { libc::syscall(libc::SYS_membarrier, libc::MEMBARRIER_CMD_QUERY, 0) };
        of(kinds).ok_or_else(|| format!("this system has no barrier for new code (membarrier: {kinds})"))
    };
    #[cfg(not(all(target_arch = "aarch64", any(target_os = "linux", target_os = "android"))))]
    Ok(Barrier::None)
}

/// The barrier among the kinds the query names, a bit each; a negative answer is a call refused.
#[cfg(any(test, all(target_arch = "aarch64", any(target_os = "linux", target_os = "android"))))]
fn of(kinds: core::ffi::c_long) -> Option<Barrier> {
    /// `MEMBARRIER_CMD_GLOBAL`.
    const GLOBAL: core::ffi::c_long = 1;
    /// `MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE` and the registering it needs first.
    const SYNC_CORE: core::ffi::c_long = 32 | 64;
    if kinds < 0 {
        None
    } else if kinds & SYNC_CORE == SYNC_CORE {
        Some(Barrier::Fast)
    } else if kinds & GLOBAL != 0 {
        Some(Barrier::Slow)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Barrier, barrier, of};

    #[test]
    fn the_kernel_s_answer_names_the_barrier() {
        // as Android 15 and 17 answered, and Android 10 with a kernel of 4.14
        assert_eq!(of(0x27F), Some(Barrier::Fast));
        assert_eq!(of(0x19), Some(Barrier::Slow));
        // the core's sync without its registering, neither kind, and the call refused
        assert_eq!(of(0x21), Some(Barrier::Slow));
        assert_eq!(of(0x18), None);
        assert_eq!(of(-1), None);
    }

    #[test]
    fn the_translator_s_own_hosts_have_one() {
        barrier().unwrap();
    }
}
