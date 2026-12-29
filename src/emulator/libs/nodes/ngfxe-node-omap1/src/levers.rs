// SPDX-License-Identifier: MPL-2.0

//! The node's speed switches by name ([`PhoneIo::set_speed`](ngfxe_emu_core::PhoneIo::set_speed)). The machine is the
//! same either way, and no snapshot carries them.

use crate::mpu_xlat_setup::{MpuXlatMode, MpuXlatSetup};
use crate::node::Omap1Node;

/// An access that moved nothing a device phase looks at lets the MPU run on (`crate::quiet`). On as built.
pub const QUIET_ACCESS: &str = "quiet-access";
/// The words of the codec's port wait beside a sleeping MPU until something could see them (`crate::late_words`). On as
/// built.
pub const LATE_WORDS: &str = "late-words";
/// The MPU's code runs translated ([`crate::mpu_xlat_setup`]), in a build with an executor. Off as built, so it is not
/// among [`ALL`].
pub const MPU_XLAT: &str = "mpu-xlat";
/// The same with each translated run compared with the interpreter's, for the tests.
pub const MPU_XLAT_CHECK: &str = "mpu-xlat.check";

/// The DSP's code runs translated ([`Omap1Node::set_dsp_xlat`]), in a build with an executor. Off as built.
pub const DSP_XLAT: &str = "app-dsp-xlat";

/// The switches that are on as built.
pub const ALL: [&str; 2] = [QUIET_ACCESS, LATE_WORDS];

/// The switches the apps turn on besides ([`PhoneIo::app_speed_switches`](ngfxe_emu_core::PhoneIo::app_speed_switches)).
pub const APP: [&str; 2] = [MPU_XLAT, DSP_XLAT];

impl Omap1Node {
    /// Sets switch `name`; `false` where the node has none of that name.
    pub(crate) fn set_lever(&mut self, name: &str, on: bool) -> bool {
        match name {
            QUIET_ACCESS => self.fab.quiet = on,
            LATE_WORDS => self.fab.late.on = on,
            MPU_XLAT => self.switch_mpu_xlat(MpuXlatMode::On, on),
            MPU_XLAT_CHECK => self.switch_mpu_xlat(MpuXlatMode::Check, on),
            DSP_XLAT => self.dsp_refused = self.set_dsp_xlat(on).err(),
            _ => return false,
        }
        true
    }

    /// The translator in `mode`, or off. Where none can be made the MPU's code is interpreted, as in a build without
    /// one, and the report says why.
    fn switch_mpu_xlat(&mut self, mode: MpuXlatMode, on: bool) {
        let mode = if on { mode } else { MpuXlatMode::Off };
        if self.mpu_xlat_mode() != mode {
            self.mpu_refused = self.set_mpu_xlat(mode, MpuXlatSetup::default()).err();
        }
    }
}
