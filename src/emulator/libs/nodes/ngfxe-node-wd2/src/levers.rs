// SPDX-License-Identifier: MPL-2.0

//! Execution switches for comparing a WD2 node with ordinary stepping.
//! The session sets them on the node after a restore. They never enter a snapshot.

/// An empty read of a controller's SOURCE need not bring a quiet device phase forward.
pub const QUIET_SOURCE: &str = "quiet-source";
/// Run complete steps together while the DSP is gated, within the machine's plain horizon.
pub const MCU_BATCH: &str = "mcu-batch";
/// In an MCU batch, keep the DSP inputs just sampled where a quiet phase cannot change them.
pub const DSP_SAMPLE: &str = "dsp-sample";

/// The names accepted through the phone's speed controls. All are off by default.
pub const ALL: [&str; 3] = [QUIET_SOURCE, MCU_BATCH, DSP_SAMPLE];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Levers {
    pub(crate) quiet_source: bool,
    pub(crate) mcu_batch: bool,
    pub(crate) dsp_sample: bool,
}

impl Levers {
    pub(crate) fn set(&mut self, name: &str, on: bool) -> bool {
        let slot = match name {
            QUIET_SOURCE => &mut self.quiet_source,
            MCU_BATCH => &mut self.mcu_batch,
            DSP_SAMPLE => &mut self.dsp_sample,
            _ => return false,
        };
        *slot = on;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_switches_start_off() {
        let mut v = Levers::default();
        assert!(!v.quiet_source && !v.mcu_batch && !v.dsp_sample);
        for (i, key) in ALL.into_iter().enumerate() {
            assert!(v.set(key, true));
            assert_eq!([v.quiet_source, v.mcu_batch, v.dsp_sample], [i == 0, i == 1, i == 2]);
            let before = v;
            assert!(!v.set("unknown", false));
            assert_eq!(v, before);
            assert!(v.set(key, false));
            assert_eq!(v, Levers::default());
        }
    }
}
