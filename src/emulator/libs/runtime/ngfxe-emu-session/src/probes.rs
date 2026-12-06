// SPDX-License-Identifier: MPL-2.0

//! The probes' options as the machine's configuration. The end-of-run report's sections for the probes, `--watch-pc`
//! and the outputs come from the node's report (`PhoneIo::report`), placed by `crate::end`; none is printed
//! under `--quiet`. The live lines (`MMIO`, `UEM`, `WATCH`, `swi`, `LIGHTS`, `VIBRA`, `BUZZER`) are the node's
//! diagnostics on stdout, in order with the machine's other lines.

use ngfxe_emu_instruments::polldet;
use ngfxe_emu_instruments::probe::{self, ProbeConfig};
use ngfxe_emu_proto::options::{MMIO_WINDOWS_MAX, POLL_K_DEFAULT, ProbeOptions, WATCH_MAX};

// The probes' caps are written twice: the protocol's, which a command line is checked against, and the mechanism's,
// past which the probes refuse their configuration (the protocol cannot name the mechanism's). This crate sees both
// and fails the build where they differ; likewise the poll detector's default threshold (`--poll-k`). This module's
// tests hold the probes' defaults equal, and `crate::open` the rewind ring's cap.
const _: () = assert!(MMIO_WINDOWS_MAX == probe::MAX_WINDOWS && WATCH_MAX == probe::MAX_WATCH);
const _: () = assert!(POLL_K_DEFAULT == polldet::DEFAULT_K);

/// The probes `o` arms, as the machine takes them (`RunKnobs::probes`; `--watch-pc` and `--swi-log` are
/// `RunKnobs::watch_pc` and `swi_log`, `--report-top` the report's).
#[must_use]
pub fn probe_config(o: &ProbeOptions) -> ProbeConfig {
    ProbeConfig {
        windows: o.mmio_windows.iter().map(|w| (w.lo, w.hi)).collect(),
        log_max: o.log_max,
        uem_regs: o.uem_regs,
        mmio_hist: o.mmio_hist,
        watch: o.watch.clone(),
        watch_max: o.watch_max,
        pc_hist: o.pc_hist,
        coverage: o.coverage || o.coverage_out.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_emu_proto::common::HostPath;
    use ngfxe_emu_proto::options::MmioWindow;

    use super::*;

    #[test]
    fn the_options_map_one_to_one() {
        let o = ProbeOptions {
            mmio_windows: alloc::vec![MmioWindow {
                lo: 0x0601_0200,
                hi: 0x0601_024F
            }],
            log_max: 7,
            uem_regs: 0x0013_0000,
            mmio_hist: true,
            watch: alloc::vec![0x0138_D5A6],
            watch_max: 3,
            pc_hist: true,
            watch_pc: 0x10,
            report_top: 5,
            coverage: false,
            coverage_out: None,
        };
        let c = probe_config(&o);
        assert_eq!(c.windows, alloc::vec![(0x0601_0200, 0x0601_024F)]);
        assert_eq!((c.log_max, c.uem_regs, c.watch_max), (7, 0x0013_0000, 3));
        assert!(c.mmio_hist && c.pc_hist && c.per_step() && c.armed());
        assert!(
            !probe_config(&ProbeOptions::default()).armed(),
            "nothing armed by default"
        );
    }

    #[test]
    fn either_coverage_flag_arms_the_table() {
        let table = |coverage, out: Option<&str>| {
            let c = probe_config(&ProbeOptions {
                coverage,
                coverage_out: out.map(|p| HostPath(p.into())),
                ..ProbeOptions::default()
            });
            assert_eq!((c.coverage, c.coverage), (c.armed(), c.wants_mmio()));
            assert!(!c.per_step(), "the plain runs stay");
            c.coverage
        };
        assert!(!table(false, None));
        assert!(table(true, None));
        assert!(table(false, Some("c.tsv")));
    }

    /// The defaults are written twice, `ProbeOptions::default()` for a session and `ProbeConfig::default()` for a
    /// machine built without one: the same machine either way.
    #[test]
    fn the_protocols_defaults_are_the_mechanisms() {
        assert_eq!(probe_config(&ProbeOptions::default()), ProbeConfig::default());
    }
}
