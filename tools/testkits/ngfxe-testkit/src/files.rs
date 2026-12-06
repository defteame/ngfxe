// SPDX-License-Identifier: MPL-2.0

//! File access for trials (the libraries' tests may not touch the filesystem themselves, the host boundary): reading a
//! file, listing a directory tree, and reading one member of an archive zip without extracting the rest.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Reads a whole file.
///
/// # Errors
/// The I/O error, naming the file.
pub fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The entries of one directory: `(name, is a directory)`, sorted by name.
///
/// # Errors
/// The I/O error, naming the directory.
pub fn list_dir(dir: &Path) -> Result<Vec<(String, bool)>, String> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        let is_dir = e.file_type().map_err(|e| e.to_string())?.is_dir();
        out.push((e.file_name().to_string_lossy().into_owned(), is_dir));
    }
    out.sort();
    Ok(out)
}

/// Every file under `dir`: `(path relative to dir with '/' separators, full path)`, sorted.
///
/// # Errors
/// The I/O error, naming the directory.
pub fn walk(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut out = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((d, rel)) = stack.pop() {
        for (name, is_dir) in list_dir(&d)? {
            let r = if rel.is_empty() {
                name.clone()
            } else {
                format!("{rel}/{name}")
            };
            if is_dir {
                stack.push((d.join(&name), r));
            } else {
                out.push((r, d.join(&name)));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The zip at `zip`, opened by the `zip` crate: at archive offset 0 first -- the central directory where the end
/// record says, a few reads -- and only when that does not open it with the crate's default, which searches the whole
/// file for a prepended archive's offset (zip 9 reads every byte to do it: 1.2 s for an 836 MB zip in a release
/// build, 3.4 s in the trials' profile, against 0.2 ms at offset 0; the BB5 collection's 161 GB took ten minutes to
/// list, in every process of its trials).
fn open_zip(zip: &Path) -> Result<::zip::ZipArchive<fs::File>, String> {
    let open = || fs::File::open(zip).map_err(|e| format!("{}: {e}", zip.display()));
    let at_zero = ::zip::read::Config {
        archive_offset: ::zip::read::ArchiveOffset::Known(0),
    };
    match ::zip::ZipArchive::with_config(at_zero, open()?) {
        Ok(z) => Ok(z),
        Err(_) => ::zip::ZipArchive::new(open()?).map_err(|e| format!("{}: {e}", zip.display())),
    }
}

/// The bytes of `member` (its name as the zip's central directory has it) of the zip at `zip`, inflated.
///
/// # Errors
/// When the zip does not open, the member is absent, or it does not inflate.
pub fn zip_member(zip: &Path, member: &str) -> Result<Vec<u8>, String> {
    let mut z = open_zip(zip)?;
    let mut m = z
        .by_name(member)
        .map_err(|e| format!("{}!{member}: {e}", zip.display()))?;
    let mut data = Vec::with_capacity(usize::try_from(m.size()).unwrap_or(0));
    m.read_to_end(&mut data)
        .map_err(|e| format!("{}!{member}: {e}", zip.display()))?;
    Ok(data)
}

/// The listing of the zip at `zip` as the `zip` crate reads it: `(name, size, CRC-32)` per member, directories
/// included, in central-directory order.
///
/// # Errors
/// When the zip does not open.
pub fn zip_listing(zip: &Path) -> Result<Vec<(String, u64, u32)>, String> {
    let mut z = open_zip(zip)?;
    let mut out = Vec::new();
    for i in 0..z.len() {
        let m = z.by_index_raw(i).map_err(|e| e.to_string())?;
        // zip 9: a member's name is decoded fallibly (a name that does not decode is the listing's error)
        let name = m
            .name()
            .map_err(|e| format!("{}: member {i}: {e}", zip.display()))?
            .into_owned();
        out.push((name, m.size(), m.crc32()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{list_dir, read, walk, zip_listing, zip_member};
    use crate::reference::crc32;
    use crate::scratch::TempDir;
    use crate::synth::zip::{Entry, Method, build};

    /// A plain zip opens at offset 0; one behind a prefix its offsets do not count fails there and is found by the
    /// crate's search: the same listing and member either way.
    #[test]
    fn zips_open_at_offset_zero_or_by_the_crates_search() {
        let t = TempDir::new("files-zip").unwrap();
        let data = b"hello, zip".to_vec();
        let plain = build(
            &[Entry {
                name: "a.txt".into(),
                data: data.clone(),
                method: Method::Deflate,
            }],
            &[],
        );
        let mut shifted = vec![0x5A_u8; 300];
        shifted.extend_from_slice(&plain);
        let at_zero = ::zip::read::Config {
            archive_offset: ::zip::read::ArchiveOffset::Known(0),
        };
        assert!(::zip::ZipArchive::with_config(at_zero, std::io::Cursor::new(&shifted)).is_err());
        for (name, bytes) in [("plain.zip", &plain), ("shifted.zip", &shifted)] {
            t.write(name, bytes).unwrap();
            let p = t.path().join(name);
            assert_eq!(
                zip_listing(&p).unwrap(),
                vec![("a.txt".to_owned(), 10, crc32(&data))],
                "{name}"
            );
            assert_eq!(zip_member(&p, "a.txt").unwrap(), data, "{name}");
        }
    }

    #[test]
    fn reads_and_walks() {
        let t = TempDir::new("files-test").unwrap();
        t.write("a.bin", b"x").unwrap();
        std::fs::create_dir(t.path().join("sub")).unwrap();
        std::fs::write(t.path().join("sub").join("b.ini"), b"[s]").unwrap();
        assert_eq!(read(&t.path().join("a.bin")).unwrap(), b"x");
        assert_eq!(
            list_dir(t.path()).unwrap(),
            vec![("a.bin".to_owned(), false), ("sub".to_owned(), true)]
        );
        let w: Vec<String> = walk(t.path()).unwrap().into_iter().map(|(r, _)| r).collect();
        assert_eq!(w, vec!["a.bin", "sub/b.ini"]);
    }
}
