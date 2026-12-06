// SPDX-License-Identifier: MPL-2.0

//! `check-features` (the feature bundles build): the rows of the steps' table that are feature bundles
//! ([`super::steps::Run::Feature`]: the fast tier's and the default tier's builds without a family, the table's words
//! say what each proves), run alone, each on its own line with its time.

use std::path::Path;
use std::time::Instant;

use anyhow::Result;

use super::runner::{Outcome, Runner};
use super::steps::{Run, STEPS};

/// `check-features`: the feature bundles' rows of the table, in its order.
pub(crate) fn check_features(root: &Path) -> Result<bool> {
    let t0 = Instant::now();
    let mut r = Runner::new(root, false);
    for row in STEPS.iter().filter(|s| matches!(s.run, Run::Feature(..))) {
        r.row(row);
    }
    let failed = r.steps.iter().filter(|s| matches!(s.outcome, Outcome::Fail(_))).count();
    println!(
        "check-features: {} passed, {failed} failed in {:.0} s",
        r.steps.len() - failed,
        t0.elapsed().as_secs_f64()
    );
    Ok(failed == 0)
}
