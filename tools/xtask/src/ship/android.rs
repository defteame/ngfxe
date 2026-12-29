// SPDX-License-Identifier: MPL-2.0

//! `android`: the Android app's build (`docs/architecture/apps.md#the-android-app`). It runs on a Mac or on Linux:
//! Google's tools for Windows are not pinned here. Reading a finished file (`check`) needs none of them.
//!
//! - `android setup [--accept LICENCE]`: the tools of `deploy/android/tools.toml`, fetched and unpacked ([`setup`]).
//! - `android build [OPTIONS]`: the app's file, built and checked ([`build`]).
//! - `android check FILE [--debug | --signed]`: a file of the app's held to what it may hold ([`check`]).
//! - `android test`: the shell made, and what of it needs no Android run on this computer ([`mod@test`]).
//!
//! The gate runs the last one, and clippy over the library for Android ([`build::lint`]).

pub(crate) mod build;
pub(crate) mod check;
mod elf;
mod manifest;
pub(crate) mod setup;
mod signed;
pub(crate) mod test;

use std::path::Path;

use anyhow::{Result, bail};

const USAGE: &str = "usage: cargo xtask android setup [--accept LICENCE] | build [--no-web] [--debug] [--version V] \
                     [--build N] [--id ID] [--profile FILE] | check FILE [--debug | --signed] | test";

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    match rest.split_first() {
        Some((c, rest)) if c == "setup" => setup::command(root, rest),
        Some((c, rest)) if c == "build" => build::command(root, rest),
        Some((c, rest)) if c == "check" => check::command(root, rest),
        Some((c, [])) if c == "test" => test::command(root),
        _ => bail!("{USAGE}"),
    }
}
