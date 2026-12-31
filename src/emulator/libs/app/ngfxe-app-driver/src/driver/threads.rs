// SPDX-License-Identifier: MPL-2.0

//! The threads the phone runs on ([`ngfxe_app_model::threads`]): as it opens, the parts its host has no thread for stay
//! on the main one ([`Host::threads_most`]); while it runs, one line of its log says how many run and why no more
//! ([`Host::threads_lent`]). The phone does the same with any number.

use ngfxe_app_model::threads::{Lent, Parts, Threads, Told, parts_of};
use ngfxe_emu_session::surface::{Inspection, names};
use ngfxe_emu_session::{Session, Spawner};

use super::host::Host;

/// The counter of a part's inspector ([`names::SECOND_CORE`]) that says its thread has ended.
const LOST: &str = "lost";

/// The running phone's parts that can each have a thread of their own, and what its log was told of them.
#[derive(Debug)]
pub(super) struct Beside {
    parts: Parts,
    /// When it was opened, by the host's clock.
    from_us: u64,
    told: Told,
}

impl Beside {
    /// Those of a phone just opened, before its first step; `core` starts a thread for one.
    pub(super) fn new<H: Host>(s: &mut Session, core: Option<&Spawner>, h: &mut H) -> Beside {
        let all = parts_of(&s.app_speed());
        let parts = Parts {
            count: u8::try_from(all.len()).unwrap_or(u8::MAX),
            joined: s.joined(),
        };
        if parts.count != 0 {
            let most = usize::from(h.threads_most(parts, core));
            for name in all.into_iter().skip(most) {
                s.set_speed(name, false);
            }
        }
        Beside {
            parts,
            from_us: h.wall_us(),
            told: Told::default(),
        }
    }

    /// The line for the phone's log, when one is due ([`Told::next`]); its run `ends`.
    pub(super) fn line<H: Host>(&mut self, s: &Session, h: &H, ends: bool) -> Option<String> {
        let lent = if self.parts.count == 0 {
            Lent::NONE
        } else {
            let all = s.inspect_all(names::SECOND_CORE);
            let lost = all.iter().filter(|(_, i)| ended(i)).count();
            h.threads_lent(self.parts, u8::try_from(lost).unwrap_or(u8::MAX))
        };
        let run_us = h.wall_us().saturating_sub(self.from_us);
        self.told.next(Threads::new(self.parts.count, lent), run_us, ends)
    }
}

/// Whether the part this inspector's reading is of has lost its thread.
fn ended(i: &Inspection) -> bool {
    matches!(i, Inspection::Counters(c) if c.iter().any(|&(k, n)| k == LOST && n != 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_says_that_its_thread_ended() {
        let at = |lost| Inspection::Counters(vec![(names::SECOND_CORE_MS, 42), (LOST, lost)]);
        assert_eq!([ended(&at(0)), ended(&at(1))], [false, true]);
        assert!(
            !ended(&Inspection::Counters(vec![(names::SECOND_CORE_MS, 42)])),
            "one that counts none"
        );
        assert!(!ended(&Inspection::Text(String::from(LOST))));
    }
}
