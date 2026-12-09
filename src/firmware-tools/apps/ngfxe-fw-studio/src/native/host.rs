// SPDX-License-Identifier: MPL-2.0

//! The native host's files, for the desktop program's host (`core_thread`) and the headless `--out`: exports written
//! under a temporary name and renamed (refused inside a git work tree unless allowed), and the die cache's dies offered
//! in the File menu.

use std::path::Path;

use crate::model::explorer::Finished;

/// The dies of the die cache under `cache`: each build's newest revision's `final.nor`, as (`<build> (r<N>)`, path).
#[must_use]
pub fn cached_dies(cache: Option<&Path>) -> Vec<(String, String)> {
    let Some(root) = cache else {
        return Vec::new();
    };
    let Ok(builds) = std::fs::read_dir(root.join("dies")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for b in builds.flatten() {
        if let Some((k, die)) = ngfxe_fw_host::roots::newest_die(&b.path()) {
            out.push((
                format!("{} (r{k})", b.file_name().to_string_lossy()),
                die.display().to_string(),
            ));
        }
    }
    out.sort();
    out
}

/// Writes `bytes` to `path` with the tools' export write (`ngfxe_fw_host::write_file`).
pub use ngfxe_fw_host::write_file;

/// An export written to `to`: a phone's file dated as the phone dated it, and what is said of it, the bytes and where.
#[must_use]
pub fn delivered(f: &Finished, to: &str) -> String {
    if let Some(t) = f.time.as_deref() {
        ngfxe_fw_host::set_time(Path::new(to), t);
    }
    format!("Wrote {} B to {to}", f.bytes.len())
}
