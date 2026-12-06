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

/// What an export's delivery says: the bytes, where, and how many ranges of unit data were masked.
#[must_use]
pub fn delivered(f: &Finished, to: &str) -> String {
    format!("Wrote {} B to {to}{}", f.bytes.len(), masked_words(f.masked))
}

/// ` (3 unit data ranges masked)` after an export's or a download's words; nothing where none was masked.
#[must_use]
pub fn masked_words(masked: usize) -> String {
    match masked {
        0 => String::new(),
        1 => String::from(" (1 unit data range masked)"),
        n => format!(" ({n} unit data ranges masked)"),
    }
}
