// SPDX-License-Identifier: MPL-2.0

//! [`RunKnobs`]: the knobs every node crate takes, whatever its line: the instruments a run arms, whether the models
//! print their own lines, and the watchdog's kind. Each node crate's options hold them as one `run` field beside its
//! own knobs, so the assembly hands them to whichever node it builds as one value.

use alloc::vec::Vec;

use crate::polldet;
use crate::probe::ProbeConfig;

/// The knobs every node crate takes. The defaults are those of a run with no flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunKnobs {
    /// `--quiet`: the models' own lines not printed (their counts still kept).
    pub quiet: bool,
    /// A starved watchdog latches power off (the default; `--wdt-permissive` counts and re-arms it).
    pub wdt_strict: bool,
    /// The probes and the coverage table.
    pub probes: ProbeConfig,
    /// The poll detector's threshold (`--poll-k`; [`polldet::DEFAULT_K`] by default). The command line refuses 0. Set
    /// in code, 0 is a threshold of 0 on the UPP node and the detector's default on the TIKU node.
    pub poll_k: u32,
    /// `--fold-at`: the steps whose fold the run reports.
    pub fold_at: Vec<u64>,
    /// `--watch-pc` (0: none).
    pub watch_pc: u32,
    /// `--swi-log`: each SWI and the `r0` its caller resumes with.
    pub swi_log: bool,
}

impl Default for RunKnobs {
    fn default() -> Self {
        RunKnobs {
            quiet: false,
            wdt_strict: true,
            probes: ProbeConfig::default(),
            poll_k: polldet::DEFAULT_K,
            fold_at: Vec::new(),
            watch_pc: 0,
            swi_log: false,
        }
    }
}
