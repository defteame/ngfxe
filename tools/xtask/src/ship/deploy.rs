// SPDX-License-Identifier: MPL-2.0

//! **`cargo xtask deploy`** — ngfxe's ways to run it, checked. `deploy/` holds the generic ones — the gateway's Helm
//! chart (`deploy/charts/ngfxe-gateway`), the local stack (`deploy/local`), the app's environments (`deploy/env`), the
//! images' listings — and ngfxe's own pipeline and hosting beside them: the publish step (`deploy/publish`), the wait
//! on Argo CD (`deploy/argocd`), the bump's commit (`deploy/bump`), the Workers that serve its app and site
//! (`deploy/workers`) and its hosted environments' values beside the chart. A deployment takes the chart by version
//! and the image by digest from ngfxe's releases, which ngfxe's workflows publish with `deploy/publish/gateway.sh`;
//! only the cluster's own infrastructure lives in a repository of its own.
//!
//! - `deploy check` — [`check`]: the pins' age, the chart rendered with each of its `ci/` values and held to its rules
//!   and its schemas, the workflows' rules and actionlint, the shell scripts and the workflows' `run:` blocks under
//!   shellcheck; no account touched.
//! - `deploy tools` — every pinned tool fetched and checked ([`tools`]).

use std::path::Path;

use anyhow::{Result, bail};

pub(crate) mod check;
pub(crate) mod lint;
pub(crate) mod tools;
pub(crate) mod versions;

/// The gateway's chart, from the repository's root.
pub(crate) const CHART: &str = "deploy/charts/ngfxe-gateway";

const USAGE: &str = "usage: cargo xtask deploy check | deploy tools";

/// `cargo xtask deploy …`.
pub(crate) fn command(root: &Path, args: &[String]) -> Result<bool> {
    match args.split_first() {
        Some((c, rest)) if c == "check" => check::command(root, rest),
        Some((c, _)) if c == "tools" => {
            let v = versions::Versions::read(root)?;
            for name in v.tools.keys() {
                tools::tool(root, &v, name)?;
            }
            println!("deploy tools: {} tools here, each checked", v.tools.len());
            Ok(true)
        }
        _ => bail!("{USAGE}"),
    }
}
