// SPDX-License-Identifier: MPL-2.0

//! The probe's options through `ngfxe-args`' parsers and the session's mapping, on hand-written numbers: windows by
//! range, length and address, their refusals, watches with the Thumb bit dropped, and the watch's result. The MMIO hook
//! and the pc histogram are tested in `ngfxe-emu-instruments`' `tests/probe.rs`.

use ngfxe_args::values;
use ngfxe_emu_instruments::probe::Probe;
use ngfxe_emu_proto::options::ProbeOptions;
use ngfxe_emu_session::probes::probe_config;

#[test]
fn the_probes_options_parse_and_apply() {
    let mut w = Vec::new();
    assert!(values::mmio_windows(&mut w, "0x06010200..0x0601024F"));
    assert!(values::mmio_windows(&mut w, "0x06010400+0x42,0x0600B000"));
    assert_eq!(w.len(), 3);
    assert_eq!(w[0].hi, 0x0601_024F);
    assert_eq!(w[1].hi, 0x0601_0441);
    assert_eq!(w[2].lo, 0x0600_B000);
    assert_eq!(w[2].hi, 0x0600_B000);
    assert!(!values::mmio_windows(&mut w, "0x10..0x08"));
    assert!(!values::mmio_windows(&mut w, "zz"));

    let mut pcs = Vec::new();
    assert!(values::watches(&mut pcs, "0x0138D5A7,0x01447708"));
    assert_eq!(pcs.len(), 2);
    assert_eq!(pcs[0], 0x0138_D5A6, "the Thumb bit is dropped");

    let o = ProbeOptions {
        mmio_windows: w,
        watch: pcs,
        ..ProbeOptions::default()
    };
    let p = Probe::new(&probe_config(&o)).expect("the test's numbers are accepted");
    assert!(p.watch_maybe(0x0138_D5A6));
    assert!(p.wants_mmio() && p.per_step());
    assert_eq!(p.watches().count(), 2);
}
