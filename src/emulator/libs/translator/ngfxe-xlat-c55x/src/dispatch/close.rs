// SPDX-License-Identifier: MPL-2.0

//! **A useless block's trial** ([`DispatchOptions::close_trial`]). A block that leaves at its first bundle in most of
//! its runs is dropped and its address closed, but the dispatcher counts only the runs it enters itself: a pass through a
//! link in the blocks' code goes uncounted, and most passes that run well come that way. So before the drop the links in
//! the code into the block are taken out and its next [`PASSES`] passes are counted whole. It is dropped if most of them
//! left at once, else it stays, its links set again as they are followed, and its next trial waits for eight times as
//! many early exits.

use super::*;
use crate::cache::Variant;

/// The passes a trial counts.
const PASSES: u64 = 128;
/// The early exits before a block's first trial: what the rule without trials drops it at.
pub(super) const EARLY: u32 = 32;

/// The trials passed that still raise the count before the next one (`EARLY` times 8 for each: 2^26 early exits).
const MOST_PASSED: u8 = 7;

/// What a block's counts ask for ([`judge`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    /// Nothing yet.
    Go,
    /// The links into it taken out: its trial begins.
    Try,
    /// Dropped.
    Drop,
}

/// The verdict over a block by its runs and early exits since its counts began, moved on to the trial's next stage.
fn judge(runs: &mut u64, zero: &mut u32, trial: &mut bool, passed: &mut u8) -> Verdict {
    let most = u64::from(*zero) * 2 > *runs;
    let verdict = if !*trial {
        if *zero < EARLY << (3 * u32::from(*passed)) || !most {
            return Verdict::Go;
        }
        *trial = true;
        Verdict::Try
    } else if u64::from(*zero) * 2 > PASSES {
        return Verdict::Drop;
    } else if *runs < PASSES {
        return Verdict::Go;
    } else {
        *trial = false;
        *passed = (*passed + 1).min(MOST_PASSED);
        Verdict::Go
    };
    (*runs, *zero) = (0, 0);
    verdict
}

impl<E: Executor<C55x<R>>, R: Geometry> Dispatcher<E, R> {
    /// Whether block `r`, a run of it just counted, is dropped as useless now; a trial begins or ends here.
    pub(super) fn tried_useless(&mut self, r: Ref) -> bool {
        let Some(Variant {
            runs,
            zero,
            trial,
            passed,
            ..
        }) = self.cache.get_mut(r)
        else {
            return false;
        };
        let was = *trial;
        let verdict = judge(runs, zero, trial, passed);
        let kept = was && !*trial;
        match verdict {
            Verdict::Go => {
                self.stats.trials_kept += u64::from(kept);
                false
            }
            Verdict::Try => {
                self.stats.trials += 1;
                self.unlink_into((r, 0));
                false
            }
            Verdict::Drop => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `passes` passes, `early(i)` whether pass `i` leaves at once; the verdicts met, with their pass.
    fn run(passes: u32, early: impl Fn(u32, bool) -> Option<bool>) -> Vec<(u32, Verdict)> {
        let (mut runs, mut zero, mut trial, mut passed) = (0, 0, false, 0);
        let mut out = Vec::new();
        for i in 0..passes {
            // a pass no one counts
            let Some(left) = early(i, trial) else { continue };
            runs += 1;
            zero += u32::from(left);
            let v = judge(&mut runs, &mut zero, &mut trial, &mut passed);
            if v != Verdict::Go {
                out.push((i, v));
            }
            if v == Verdict::Drop {
                break;
            }
        }
        out
    }

    #[test]
    fn a_block_that_always_leaves_is_dropped() {
        assert_eq!(run(1000, |_, _| Some(true)), [(31, Verdict::Try), (96, Verdict::Drop)]);
    }

    #[test]
    fn a_block_the_links_run_well_stays() {
        // one pass in twenty leaves at once; the good ones come by a link, counted in a trial alone
        let seen = |i: u32, trial: bool| match (i.is_multiple_of(20), trial) {
            (true, _) => Some(true),
            (false, true) => Some(false),
            (false, false) => None,
        };
        let v = run(100_000, seen);
        assert!(v.iter().all(|v| v.1 == Verdict::Try), "{v:?}");
        // after 32, 256 and 2,048 early exits
        assert_eq!(v.len(), 3, "{v:?}");
    }
}
