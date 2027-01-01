// SPDX-License-Identifier: MPL-2.0

//! `android`: the Android app's build (`docs/architecture/apps.md#the-android-app`). It runs on a Mac or on Linux:
//! Google's tools for Windows are not pinned here. Reading a finished file (`check`) needs none of them.
//!
//! - `android setup [--accept LICENCE | --sdk DIR] [--signing]`: the tools of `deploy/android/tools.toml`, fetched and
//!   unpacked or taken from an SDK on the machine ([`setup`]); all of them, or those alone that sign a file.
//! - `android build [OPTIONS]`: the app's file, built and checked ([`build`]).
//! - `android check FILE [--debug | --signed]`: a file of the app's held to what it may hold ([`check`]).
//! - `android sign FILE OUT`: a release's file signed with the project's key, in the release workflow ([`sign`]).
//! - `android test`: the shell made, and what of it needs no Android run on this computer ([`mod@test`]).
//!
//! The gate runs the last one, and clippy over the library for Android ([`build::lint`]).

pub(crate) mod build;
pub(crate) mod check;
mod elf;
mod manifest;
pub(crate) mod setup;
mod sign;
mod signed;
pub(crate) mod test;

use std::path::Path;

use anyhow::{Result, bail};

const USAGE: &str = "usage: cargo xtask android setup [--accept LICENCE | --sdk DIR] [--signing] | build [--no-web] \
                     [--debug] [--version V] [--build N] [--id ID] [--counts-required] [--no-oldest] | \
                     check FILE [--debug | --signed] | sign FILE OUT | test";

/// Why nothing is compiled for Android on this machine, or none where it can be.
///
/// # Errors
/// The tools' pins do not read.
pub(crate) fn not_built_here(root: &Path) -> Result<Option<String>> {
    not_built(setup::PINNED_HERE, || setup::missing(root))
}

/// [`not_built_here`]'s rule: `pinned`, whether there are tools for this kind of machine; `missing`, what of them is not
/// fetched yet.
fn not_built(pinned: bool, missing: impl FnOnce() -> Result<Option<String>>) -> Result<Option<String>> {
    match pinned {
        true => missing(),
        false => Ok(Some(
            "the Android app is built on a Mac (arm64) or Linux (x86-64)".to_owned(),
        )),
    }
}

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    match rest.split_first() {
        Some((c, rest)) if c == "setup" => setup::command(root, rest),
        Some((c, rest)) if c == "build" => build::command(root, rest),
        Some((c, rest)) if c == "check" => check::command(root, rest),
        Some((c, rest)) if c == "sign" => sign::command(root, rest),
        Some((c, [])) if c == "test" => test::command(root),
        _ => bail!("{USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    use super::not_built;

    #[test]
    fn a_machine_without_the_tools_builds_nothing_for_android_and_says_why() {
        let fetched = || Ok(None);
        assert!(not_built(true, fetched).unwrap().is_none());
        assert!(not_built(false, fetched).unwrap().unwrap().contains("a Mac"));
        let none = || Ok(Some(String::from("no ndk")));
        assert_eq!(not_built(true, none).unwrap().unwrap(), "no ndk");
        assert!(not_built(true, || anyhow::bail!("not a table")).is_err());
    }
}
