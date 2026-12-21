// SPDX-License-Identifier: MPL-2.0

//! Execution switches for comparing a WD2 node with ordinary stepping.
//! The session sets them on the node after a restore. They never enter a snapshot.

/// An empty read of a controller's SOURCE need not bring a quiet device phase forward.
pub const QUIET_SOURCE: &str = "quiet-source";
/// Run complete steps together while the DSP is gated, within the machine's plain horizon.
pub const MCU_BATCH: &str = "mcu-batch";
/// In an MCU batch, keep the DSP inputs just sampled where a quiet phase cannot change them.
pub const DSP_SAMPLE: &str = "dsp-sample";

/// Advance a verified read-only polling pass in an MCU batch with quiet SOURCE reads and DSP input reuse.
pub const MCU_WAIT: &str = "mcu-wait";

/// The app enables these switches unless explicitly overridden. The node starts with them off.
pub const ALL: [&str; 4] = [QUIET_SOURCE, MCU_BATCH, DSP_SAMPLE, MCU_WAIT];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Levers {
    pub(crate) quiet_source: bool,
    pub(crate) mcu_batch: bool,
    pub(crate) dsp_sample: bool,
    pub(crate) mcu_wait: bool,
}

impl Levers {
    pub(crate) fn set(&mut self, name: &str, on: bool) -> bool {
        let slot = match name {
            QUIET_SOURCE => &mut self.quiet_source,
            MCU_BATCH => &mut self.mcu_batch,
            DSP_SAMPLE => &mut self.dsp_sample,
            MCU_WAIT => &mut self.mcu_wait,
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
        assert!(!v.quiet_source && !v.mcu_batch && !v.dsp_sample && !v.mcu_wait);
        for (i, key) in ALL.into_iter().enumerate() {
            assert!(v.set(key, true));
            assert_eq!(
                [v.quiet_source, v.mcu_batch, v.dsp_sample, v.mcu_wait],
                [i == 0, i == 1, i == 2, i == 3]
            );
            let before = v;
            assert!(!v.set("unknown", false));
            assert_eq!(v, before);
            assert!(v.set(key, false));
            assert_eq!(v, Levers::default());
        }
    }
}
