// SPDX-License-Identifier: MPL-2.0

//! What the crate's tests over a die share: the die, or the loud skip.

use std::path::PathBuf;

use ngfxe_testkit::corpus::{self, CacheError};
use ngfxe_testkit::trial::{require_inputs, say};

/// The build the tests run: RH-20 04.08.
pub(crate) const BUILD: &str = "rh20-0408";

/// The die of [`BUILD`] (the test kit's resolver: its newest factory revision's in `ngfxe factory`'s cache), or `None`
/// after printing `SKIP <test>: <why>`. A cache root that is set but missing fails the test, and so does an absent die
/// when `NGFXE_REQUIRE_CORPUS` is set (the firmware tier).
pub(crate) fn die_or_skip(test: &str) -> Option<PathBuf> {
    die_of(BUILD, test)
}

/// [`die_or_skip`] for `build`.
pub(crate) fn die_of(build: &str, test: &str) -> Option<PathBuf> {
    match corpus::die_or_why(build) {
        Ok(d) => Some(d),
        Err(CacheError::Usage(why)) => panic!("{test}: {why}"),
        Err(e) => {
            assert!(
                !require_inputs(),
                "{test}: input absent ({e}) and NGFXE_REQUIRE_CORPUS is set"
            );
            say(&format!("SKIP {test}: {e}"));
            None
        }
    }
}
