// SPDX-License-Identifier: MPL-2.0

//! The node's speed switches by name ([`PhoneIo::set_speed`](ngfxe_emu_core::PhoneIo::set_speed)). The machine is the
//! same either way, and no snapshot carries them.

use crate::beside::{Out, Ways, Why};
use crate::mpu_xlat_setup::{MpuXlatMode, MpuXlatSetup};
use crate::node::Omap1Node;

/// An access that moved nothing a device phase looks at lets the MPU run on (`crate::quiet`). On as built.
pub const QUIET_ACCESS: &str = "quiet-access";
/// The words of the codec's port wait beside a sleeping MPU until something could see them (`crate::late_words`). On as
/// built.
pub const LATE_WORDS: &str = "late-words";
/// The rows of the DSP's DMA wait until something could see them (`crate::late_rows`). On as built.
pub const LATE_ROWS: &str = "late-rows";
/// The MPU's code runs translated ([`crate::mpu_xlat_setup`]), in a build with an executor. Off as built, so it is not
/// among [`ALL`].
pub const MPU_XLAT: &str = "mpu-xlat";
/// The same with each translated run compared with the interpreter's, for the tests.
pub const MPU_XLAT_CHECK: &str = "mpu-xlat.check";

/// The DSP's code runs translated ([`Omap1Node::set_dsp_xlat`]), in a build with an executor. Off as built.
pub const DSP_XLAT: &str = "app-dsp-xlat";

/// The DSP runs ahead of the machine on a second fabric (`beside`), on a processor core the host lends; without one all
/// is as it was. Off as built. With a word behind a point it says how, for the tests: `turns`, on the machine's own
/// thread; `lead.N`, so many microseconds ahead at most; `after.N`, once it has been at work for so many milliseconds;
/// `tries.N`, slices of so many microseconds show what it costs there and at home, 0 none; `back.N`, every so many
/// groups of notes are taken back; `home.N`, every so many phases it comes home; `random.SEED`, both now and then;
/// `made`, the machine waits until the second fabric and the blocks of the work are made; `pays`, the DSP goes out
/// whatever it costs.
pub const TWO_CORES: &str = "app-two-cores";

/// In a browser the two translators' blocks go straight on into a block of another function
/// (`ngfxe_xlat_wasm::exec::WasmOptions::through`), where its engine can. For the translators made after it is set. Off as
/// built, and in the apps for now, so it is not in [`APP`] either; the other executors have nothing of it.
pub const XLAT_JUMPS: &str = "xlat-jumps";

/// The switches that are on as built.
pub const ALL: [&str; 3] = [QUIET_ACCESS, LATE_WORDS, LATE_ROWS];

/// The switches the apps turn on besides ([`PhoneIo::app_speed_switches`](ngfxe_emu_core::PhoneIo::app_speed_switches)),
/// in this order.
pub const APP: [&str; 3] = [MPU_XLAT, DSP_XLAT, TWO_CORES];

impl Omap1Node {
    /// Sets switch `name`; `false` where the node has none of that name.
    pub(crate) fn set_lever(&mut self, name: &str, on: bool) -> bool {
        match name {
            QUIET_ACCESS => self.fab.quiet = on,
            LATE_WORDS => self.fab.late.on = on,
            LATE_ROWS => {
                self.fab.rows_forget();
                self.fab.late_rows.on = on;
            }
            MPU_XLAT => self.switch_mpu_xlat(MpuXlatMode::On, on),
            MPU_XLAT_CHECK => self.switch_mpu_xlat(MpuXlatMode::Check, on),
            XLAT_JUMPS => self.xlat_jumps = on,
            DSP_XLAT => self.dsp_refused = self.set_dsp_xlat(on).err(),
            TWO_CORES => self.set_two_cores(on),
            _ => {
                let word = name.strip_prefix(TWO_CORES).and_then(|n| n.strip_prefix('.'));
                return word.is_some_and(|word| on && self.set_two_cores_to(word));
            }
        }
        true
    }

    /// The DSP runs on a second fabric, or no more.
    fn set_two_cores(&mut self, on: bool) {
        self.fab.out_whole(Why::Whole);
        if !on {
            self.fab.out = None;
        } else if self.fab.out.is_none() {
            let ram = self.fab.stores.bytes(self.fab.dsp_ram).len();
            let ways = Ways {
                turns: false,
                xlat: self.fab.dsp_xlat.is_some().then_some(self.xlat_jumps),
                spawn: self.accel.spawn.clone(),
                #[cfg(not(target_arch = "wasm32"))]
                core: self.accel.core.clone(),
                line: self.accel.line.clone(),
            };
            self.fab.out = Some(Out::new(ways, ram));
        }
    }

    /// The second fabric's DSP has a translator where the machine's has one: it is made anew with it, or without.
    #[cfg(mpu_xlat)]
    pub(crate) fn two_cores_xlat(&mut self) {
        let xlat = self.fab.dsp_xlat.is_some().then_some(self.xlat_jumps);
        if let Some(o) = self.fab.out.as_deref_mut()
            && core::mem::replace(&mut o.ways.xlat, xlat) != xlat
        {
            o.far = None;
        }
    }

    /// The same as `word` says it is to; `false` for a word that says nothing.
    fn set_two_cores_to(&mut self, word: &str) -> bool {
        self.set_two_cores(true);
        self.fab.out.as_deref_mut().is_some_and(|o| o.sets(word))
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
