// SPDX-License-Identifier: MPL-2.0

//! `android-library` and `android-shell`: what of the Android app a computer can hold without an Android, so that a
//! change elsewhere does not break it unseen. The app's file itself is no step: `cargo xtask android build` makes it,
//! and checks it.
//!
//! The tools are Google's, about 4 GB under a licence of their own, so a machine without them is not one that lacks an
//! input: the steps are not due there, whatever the profile, and say why.

use std::path::Path;

use anyhow::Result;

use super::runner::{Outcome, command_step, report_step};
use crate::ship::android::{build, setup, test};
use crate::util::process::CARGO;

/// Why nothing is compiled for Android on this machine, or none where it can be.
fn not_here(root: &Path) -> Option<Outcome> {
    not_due(setup::PINNED_HERE, || setup::missing(root))
}

/// [`not_here`]'s rule: `pinned`, whether there are tools for this kind of machine; `missing`, what of them is not
/// fetched yet.
fn not_due(pinned: bool, missing: impl FnOnce() -> Result<Option<String>>) -> Option<Outcome> {
    if !pinned {
        return Some(Outcome::NotDue(String::from(
            "the Android app is built on a Mac (arm64) or Linux (x86-64)",
        )));
    }
    match missing() {
        Ok(why) => why.map(Outcome::NotDue),
        Err(e) => Some(Outcome::Fail(format!("{e:#}"))),
    }
}

/// clippy over the app's library for Android itself.
pub(super) fn android_library_step(root: &Path) -> (Outcome, String) {
    if let Some(not) = not_here(root) {
        return (not, String::new());
    }
    match build::lint(root) {
        Ok(c) => command_step(root, "android-library", CARGO, c),
        Err(e) => (Outcome::Fail(format!("{e:#}")), String::new()),
    }
}

/// The app's manifest, resources and shell made, and the shell's tests run.
pub(super) fn android_shell_step(root: &Path) -> (Outcome, String) {
    match not_here(root) {
        Some(not) => (not, String::new()),
        None => report_step(test::check(root)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_without_the_tools_is_skipped_and_never_fails() {
        let fetched = || Ok(None);
        assert!(not_due(true, fetched).is_none());
        assert!(matches!(not_due(false, fetched), Some(Outcome::NotDue(why)) if why.contains("a Mac")));
        let none = || Ok(Some(String::from("no ndk")));
        assert!(matches!(not_due(true, none), Some(Outcome::NotDue(why)) if why == "no ndk"));
        // the pins themselves do not read: a fault of the tree's
        assert!(matches!(
            not_due(true, || anyhow::bail!("not a table")),
            Some(Outcome::Fail(_))
        ));
    }
}
