// SPDX-License-Identifier: MPL-2.0

//! A package's files laid loose, as a person may have them: the flash files on their own, and an unpacked folder.
//!
//! They are laid from the library's installer through the tools' facade, so the firmware stays outside git
//! (`CONTRIBUTING.md#data-and-the-clean-room`).

use std::path::{Path, PathBuf};

use ngfxe_emu_factory::BuildRecipe;

/// A file of a set: its name and its bytes.
pub type Named = (String, Vec<u8>);

/// The members `names` of the package `installer`, inside the solid archive `dpc` if given.
///
/// # Errors
/// A member the package does not hold.
pub fn members(installer: &[u8], dpc: Option<&str>, names: &[&str]) -> Result<Vec<Named>, String> {
    use ngfxe_fw_facade::package;
    let s = ngfxe_fw_facade::Session::new(
        ngfxe_fw_facade::Config::default(),
        ngfxe_fw_facade::HostServices::default(),
    )
    .map_err(|e| e.to_string())?;
    let d = ngfxe_fw_core::ctx::DefaultCtx::default();
    let ctx = d.ctx();
    let root = s
        .open_source(ngfxe_bytes::Memory::source(installer.to_vec()), "package.exe", &ctx)
        .map_err(|e| e.to_string())?;
    let from = match dpc {
        Some(dpc) => package::find(&s, root, dpc, &ctx).map_err(|e| format!("{dpc}: {e}"))?,
        None => root,
    };
    let mut out = Vec::new();
    for name in names {
        let n = package::find(&s, from, name, &ctx).map_err(|e| format!("{name}: {e}"))?;
        out.push(((*name).to_owned(), package::bytes(&s, n).map_err(|e| e.to_string())?));
    }
    Ok(out)
}

/// `r`'s flash files, as a person has them loose: the main image, the content where its package has one, the language
/// pack, the NAI file where its package lays one.
///
/// # Errors
/// As [`members`].
pub fn flash_files(r: &BuildRecipe, installer: &[u8]) -> Result<Vec<Named>, String> {
    let names: Vec<&str> = [&r.mcu, &r.ucp, &r.ppm]
        .into_iter()
        .chain(&r.nai)
        .map(String::as_str)
        .filter(|n| !n.is_empty())
        .collect();
    members(installer, r.dpc.as_deref(), &names)
}

/// The installation set's top-level `.ini` files of the package `installer`: the files an unpacked folder holds beside
/// the flash files.
///
/// # Errors
/// What walking the package fails with.
fn top_inis(installer: &[u8]) -> Result<Vec<Named>, String> {
    let s = ngfxe_fw_facade::Session::new(
        ngfxe_fw_facade::Config::default(),
        ngfxe_fw_facade::HostServices::default(),
    )
    .map_err(|e| e.to_string())?;
    let d = ngfxe_fw_core::ctx::DefaultCtx::default();
    let ctx = d.ctx();
    let root = s
        .open_source(ngfxe_bytes::Memory::source(installer.to_vec()), "package.exe", &ctx)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (name, node) in ngfxe_fw_facade::package::top_level(&s, root, &ctx).map_err(|e| e.to_string())? {
        if name.to_ascii_lowercase().ends_with(".ini") {
            out.push((
                name,
                ngfxe_fw_facade::package::bytes(&s, node).map_err(|e| e.to_string())?,
            ));
        }
    }
    Ok(out)
}

/// `files` written into the folder `dir` (made), each under its name; their paths.
///
/// # Errors
/// What writing fails with.
pub fn write(dir: &Path, files: &[Named]) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for (name, bytes) in files {
        let p = dir.join(name);
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))?;
        out.push(p);
    }
    Ok(out)
}

/// Lays `r`'s package under `dir`: its flash files loose in `dir/loose/`, and an unpacked folder `dir/<product>/`
/// (they and the installation set's `.ini` files). The loose files' paths, and the folder's.
///
/// # Errors
/// As [`flash_files`] and [`write()`]; what walking the package for its `.ini` files fails with.
pub fn lay(r: &BuildRecipe, installer: &[u8], dir: &Path) -> Result<(Vec<PathBuf>, PathBuf), String> {
    let files = flash_files(r, installer)?;
    let loose = write(&dir.join("loose"), &files)?;
    let folder = dir.join(&r.product);
    let mut all = files;
    all.extend(top_inis(installer)?);
    write(&folder, &all)?;
    Ok((loose, folder))
}
