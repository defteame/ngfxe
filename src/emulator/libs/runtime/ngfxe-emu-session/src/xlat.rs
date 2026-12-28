// SPDX-License-Identifier: MPL-2.0

//! The translators carried between sessions of one process or worker: a session's machine gives up its translators with
//! what they made ([`Session::take_xlat_caches`]) and a later session takes them in its inputs
//! ([`SessionInputs::xlat_caches`]), right after its build and the `--snapshot-in` restore, the makings still in flight
//! waited for first where wanted ([`Session::xlat_settle`]). None of it is state: each block is checked by content at
//! its first entry, so a session runs the same with carried translators, its own or none.
//!
//! The quiet signal ([`Session::mcu_asleep_share`]): the share of the last guest second's steps the MCU slept, from the
//! machine's counts of the steps it ran with the MCU's clock stopped (a phone waiting for its person sleeps nearly all
//! of them). In a machine of more than one node each has its processor, and the busiest one's share is the signal: a
//! modem that sleeps beside an engine that starts is no phone at rest.
//!
//! The translators' blocks kept between runs: a session asked to keep records ([`SessionInputs::xlat_record`], from its
//! start, a run that fills a store included) gives its translators' store as bytes ([`Session::xlat_store`]), which a
//! later run of the same firmware and build takes ([`SessionInputs::xlat_store`]) under its key (the build, the
//! machine's identity of its firmware, the target). Not state either: each block is checked by content at its first
//! entry, and a store under another key is refused whole.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use ngfxe_assembly::Assembled;
use ngfxe_emu_core::PhoneIo;
use ngfxe_emu_core::XlatCaches;
use ngfxe_emu_core::xlat::store::Key;

use crate::{Session, SessionInputs};

/// Puts the translators the inputs carry in the machine's step node in place of its own; translators the node takes
/// none of go back in the slot. Then a store's records where the inputs hold one (a line through `say`: taken, or why
/// not), and records kept from here on where asked.
pub(crate) fn carry_in(a: &mut Assembled, inputs: &SessionInputs, say: &mut dyn FnMut(String)) {
    let node = a.machine.step_node_mut();
    if let Some(c) = inputs.xlat_caches.take()
        && let Err(c) = PhoneIo::put_xlat_caches(node, c)
    {
        inputs.xlat_caches.put(c);
    }
    if let Some((b, build)) = inputs.xlat_store.get() {
        let taken = PhoneIo::put_xlat_store(node, b, &Key::new(build, &firmware_of(a.id.firmware)));
        say(match taken {
            Ok(()) => alloc::format!(
                "store     the translators' store taken: {} byte(s), each block compiled as its code is met and \
                 checked against it at its first entry",
                b.len()
            ),
            Err(why) => {
                alloc::format!("store     the translators' store is not taken ({why}): the translators start cold")
            }
        });
    }
    if inputs.xlat_record {
        PhoneIo::set_xlat_recording(a.machine.step_node_mut(), true);
    }
}

/// The firmware a store is kept for: the machine's identity of it, the hash of its MCU span its snapshots carry
/// (`SnapId::firmware`, its platform opener's) as 16 hex digits. With the build and the target it is the store's key.
fn firmware_of(firmware: u64) -> String {
    alloc::format!("{firmware:016x}")
}

impl Session {
    /// Gives up the machine's translators with what they made, their executors and code, for a later session of this
    /// process or worker ([`SessionInputs::xlat_caches`]). The machine interprets after: the session is done with.
    /// `None` without translators.
    pub fn take_xlat_caches(&mut self) -> Option<XlatCaches> {
        PhoneIo::take_xlat_caches(self.assembled.machine.step_node_mut())
    }

    /// The machine's translators' makings and compiles in flight.
    #[must_use]
    pub fn xlat_queued(&self) -> usize {
        self.assembled.machine.nodes().first().map_or(0, PhoneIo::xlat_queued)
    }

    /// The store of the machine's translators' blocks (`ngfxe_emu_core::xlat::store`) as the build `build` writes it
    /// (the app's identity of itself: its version and the SHA-256 of its own program), for a later run of this phone's
    /// firmware ([`SessionInputs::xlat_store`]): each translator's records of the blocks it holds and kept records of
    /// ([`SessionInputs::xlat_record`], or taken from a store). `None` without translators.
    #[must_use]
    pub fn xlat_store(&self, build: &str) -> Option<Vec<u8>> {
        let key = Key::new(build, &firmware_of(self.assembled.id.firmware));
        self.assembled
            .machine
            .nodes()
            .first()
            .and_then(|n| PhoneIo::xlat_store(n, &key))
    }

    /// How many records the machine's translators hold for its store ([`Session::xlat_store`]), counted without making
    /// it: a host writes the store again when it grew.
    #[must_use]
    pub fn xlat_records(&self) -> usize {
        self.assembled.machine.nodes().first().map_or(0, PhoneIo::xlat_records)
    }

    /// Waits up to `budget_us` microseconds for each translator's makings in flight (natively, on its compiler threads;
    /// in the browser, whose makers answer between the worker's turns, it takes in what is done and waits for nothing)
    /// and takes in what is done. Returns the makings still in flight: a host waits for them by calling again, its clock
    /// in hand.
    pub fn xlat_settle(&mut self, budget_us: u64) -> usize {
        PhoneIo::xlat_settle(self.assembled.machine.step_node_mut(), budget_us)
    }
}

/// The samples of the machine's counts [`Session::mcu_asleep_share`] reads: each slice's end at least an eighth of a guest
/// second after the last sample, the step count and the steps each node's processor slept by then, a few guest seconds'
/// worth.
#[derive(Debug, Default)]
pub(crate) struct Asleep {
    samples: VecDeque<(u64, Vec<u64>)>,
}

/// The samples kept: two guest seconds at eight a second.
const SAMPLES: usize = 17;

/// The steps the machine ran with the MCU's clock stopped: those it skipped asleep, the sleeping steps between them and
/// the DSP-only batches' (the general steps a gated MCU takes one at a time are not counted). Then those each of its
/// other nodes that count it waited ([`PhoneIo::waited_us`]).
fn asleep_steps(a: &Assembled) -> Vec<u64> {
    let s = a.machine.stats();
    let mcu = s
        .sleep_skipped
        .saturating_add(s.sleeping_steps)
        .saturating_add(s.dsp_batch_steps);
    let steps = |us: u64| u64::try_from(u128::from(us) * u128::from(a.facts.machine_hz) / 1_000_000);
    let beside = a.machine.nodes().iter().skip(1).filter_map(PhoneIo::waited_us);
    core::iter::once(mcu)
        .chain(beside.map(|us| steps(us).unwrap_or(u64::MAX)))
        .collect()
}

impl Asleep {
    /// Notes the counts at step `steps`, read by `asleep` where an eighth of a guest second (`hz` steps a second) passed
    /// since the last sample.
    pub(crate) fn note(&mut self, steps: u64, hz: u64, asleep: impl FnOnce() -> Vec<u64>) {
        if self
            .samples
            .back()
            .is_some_and(|&(s, _)| steps < s.saturating_add(hz / 8))
        {
            return;
        }
        if self.samples.len() == SAMPLES {
            self.samples.pop_front();
        }
        self.samples.push_back((steps, asleep()));
    }

    /// The per mille of the steps between the newest sample at least `hz` steps before `steps` and now that each processor
    /// slept (`asleep` by now), the least of them; `None` before a whole guest second was sampled.
    fn share(&self, steps: u64, asleep: &[u64], hz: u64) -> Option<u32> {
        let (s0, a0) = self.samples.iter().rev().find(|(s, _)| steps >= s.saturating_add(hz))?;
        let ds = steps - s0;
        let da = asleep
            .iter()
            .zip(a0)
            .map(|(now, then)| now.saturating_sub(*then))
            .min()?;
        u32::try_from(u128::from(da.min(ds)) * 1000 / u128::from(ds.max(1))).ok()
    }
}

impl Session {
    /// The machine's counts sampled for [`Session::mcu_asleep_share`], after a slice.
    pub(crate) fn note_asleep(&mut self) {
        let (steps, hz) = (self.steps(), self.assembled.facts.machine_hz);
        self.asleep.note(steps, hz, || asleep_steps(&self.assembled));
    }

    /// **The quiet signal**: the per mille of the last guest second's steps (a slice's length either way) in which the
    /// MCU's clock stood stopped -- a phone waiting for its person sleeps nearly all of them. `None` before the session
    /// ran a whole guest second. Of a machine of more than one node, the share of the one that slept least. Counters read,
    /// nothing run.
    #[must_use]
    pub fn mcu_asleep_share(&self) -> Option<u32> {
        let asleep = asleep_steps(&self.assembled);
        self.asleep
            .share(self.steps(), &asleep, self.assembled.facts.machine_hz)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// The share is the last whole guest second's (from the newest sample at least that old), per mille; none before a
    /// whole second; samples are taken an eighth of a second apart at most.
    #[test]
    fn the_share_is_the_last_guest_seconds() {
        let hz = 800;
        let mut a = Asleep::default();
        a.note(0, hz, || vec![0]);
        a.note(50, hz, || vec![0]);
        assert_eq!(a.samples.len(), 1, "an eighth of a second apart at most");
        assert_eq!(a.share(700, &[0], hz), None, "no whole second yet");
        for k in 1..=8 {
            a.note(100 * k, hz, || vec![0]);
        }
        assert_eq!(a.share(800, &[0], hz), Some(0));
        // asleep from step 800 on
        for k in 9..=20 {
            a.note(100 * k, hz, || vec![100 * (k - 8)]);
        }
        assert_eq!(a.share(2000, &[1200], hz), Some(1000));
        assert_eq!(a.share(1200, &[400], hz), Some(500), "from step 400: half of it asleep");
    }

    /// Of two processors the one that slept less gives the share, whichever it is.
    #[test]
    fn the_share_is_the_busier_processor_s() {
        let hz = 800;
        let mut a = Asleep::default();
        a.note(0, hz, || vec![0, 5_000]);
        for (asleep, want) in [
            ([800, 5_000], 0),
            ([800, 5_200], 250),
            ([80, 5_800], 100),
            ([800, 5_800], 1_000),
        ] {
            assert_eq!(a.share(800, &asleep, hz), Some(want), "{asleep:?}");
        }
    }
}
