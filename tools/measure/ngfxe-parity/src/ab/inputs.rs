// SPDX-License-Identifier: MPL-2.0

//! Pass A's inputs, their parts (module docs: the base's pass, made before): a file's SHA-256, the
//! variables that decide a run, the scenario files; and A's tree kept when every unit of it ran.

use super::*;

/// The SHA-256 of a file, in hex.
pub(super) fn file_sha256(f: &Path) -> Result<String, Error> {
    let bytes = std::fs::read(f).map_err(|e| Error::io("read", f, &e))?;
    Ok(ngfxe_digest::Hex(&ngfxe_digest::sha256(&bytes)).to_string())
}

/// Whether a variable of the process is one a pass's runs inherit and that can decide what they write: `NGFXE_*` —
/// but the job quota (`NGFXE_JOBS`: how many at once, never what) and the gate's own
/// (`NGFXE_SLOT*`, `NGFXE_AB_*`, `NGFXE_PARITY_*`, which reach this tool as its options or not at all) —, what the
/// roots' defaults are found by (`LOCALAPPDATA`, `APPDATA`, `HOME`, `XDG_*`), the temporary directory, and Rust's
/// backtrace and stack switches.
pub(super) fn decides_a_run(name: &str) -> bool {
    let gate = name == "NGFXE_JOBS"
        || name.starts_with("NGFXE_SLOT")
        || name.starts_with("NGFXE_AB_")
        || name.starts_with("NGFXE_PARITY_");
    (name.starts_with("NGFXE_") && !gate)
        || name.starts_with("XDG_")
        || matches!(
            name,
            "LOCALAPPDATA"
                | "APPDATA"
                | "HOME"
                | "TEMP"
                | "TMP"
                | "TMPDIR"
                | "RUST_BACKTRACE"
                | "RUST_LIB_BACKTRACE"
                | "RUST_MIN_STACK"
        )
}

/// Every file under `dir`, recursively, in order.
fn files_under(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), Error> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() {
            files_under(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

/// The files the scenario units are planned from ([`scenarios::load`]): the definitions (`tests/scenarios/`) and the
/// golden's shard tree.
pub(super) fn scenario_files(repo: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut out = Vec::new();
    files_under(&repo.join("tests").join("scenarios"), &mut out)?;
    let at = |rel: &str| rel.split('/').fold(repo.to_path_buf(), |p, c| p.join(c));
    files_under(&at(ngfxe_scenarios::shards::TREE), &mut out)?;
    Ok(out)
}

/// Every file of the device content at `dir`, recursively, in order.
pub(super) fn device_content_files(dir: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut out = Vec::new();
    files_under(dir, &mut out)?;
    Ok(out)
}

/// Moves pass A's tree to `to` when every unit of it ran ([`PassA::RunAndSave`]); says which.
pub(super) fn save_a(ra: &BTreeMap<PathBuf, Result<(), String>>, tree: &Path, to: &Path, log: &(dyn Fn(&str) + Sync)) {
    let failed = ra.values().filter(|r| r.is_err()).count();
    if failed > 0 {
        log(&format!(
            "  A's tree not kept: {failed} unit(s) of its pass did not run"
        ));
        return;
    }
    let moved = to
        .parent()
        .map_or(Ok(()), |d| {
            std::fs::create_dir_all(d).map_err(|e| Error::io("make", d, &e))
        })
        .and_then(|()| move_dir(tree, to));
    match moved {
        Ok(()) => log(&format!("  A's tree kept: {}", to.display())),
        Err(e) => log(&format!("  A's tree not kept: {e}")),
    }
}
