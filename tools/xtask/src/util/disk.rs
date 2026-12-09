// SPDX-License-Identifier: MPL-2.0

//! The free space of the drive a folder is on, for the warning about a system drive that fills
//! ([`crate::util::space`]): `GetDiskFreeSpaceExW` on Windows, declared by `windows-sys`; elsewhere not read.
//!
//! A module of xtask with `unsafe` (`repo-policy.toml` `[unsafe]`, beside the gate's clocks): the one call, and the
//! path it is handed.

#![allow(unsafe_code)] // repo-policy.toml [unsafe]: the free space of a drive (Win32)

use std::path::Path;

/// The bytes free to this user on the drive that holds the folder `dir`; `None` where the host does not say (no such
/// folder, or not Windows).
#[cfg(windows)]
pub(crate) fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt as _;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0_u64;
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that lives across the call, which only reads it; the call writes
    // one u64 through the second pointer, a live local, and takes null for the two totals it is not asked for.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &raw mut free,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

/// Not read off Windows.
#[cfg(not(windows))]
pub(crate) fn free_bytes(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::free_bytes;

    /// The drive of an existing folder says its free space on Windows; a folder that does not exist says nothing.
    #[test]
    fn a_folders_drive_says_its_free_space() {
        let here = crate::util::tree::repo_root();
        assert_eq!(free_bytes(&here).is_some(), cfg!(windows));
        assert_eq!(free_bytes(&here.join("no-such-folder-ngfxe").join("x")), None);
    }
}
