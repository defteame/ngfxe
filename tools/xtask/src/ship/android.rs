// SPDX-License-Identifier: MPL-2.0

//! `android`: the Android app's build. It runs on a Mac or on Linux: Google's tools for Windows are not pinned here.
//!
//! - `android setup [--accept LICENCE]`: the tools of `deploy/android/tools.toml`, fetched and unpacked ([`setup`]).

pub(crate) mod setup;

use std::path::Path;

use anyhow::{Result, bail};

const USAGE: &str = "usage: cargo xtask android setup [--accept LICENCE]";

pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    match rest.split_first() {
        Some((c, rest)) if c == "setup" => setup::command(root, rest),
        _ => bail!("{USAGE}"),
    }
}
