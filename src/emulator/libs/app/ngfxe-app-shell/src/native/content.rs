// SPDX-License-Identifier: MPL-2.0

//! Content picked or dropped for the phone, read from the host's files (*Install content…*; the desktop app's native
//! core reads them by these rules; the picker's names are the app model's `content::offered`): each file read whole for
//! the install flow, a folder refused, and a file far over the largest a build takes refused.

use std::path::PathBuf;

use ngfxe_app_model::content::ContentFile;

/// The largest file Install content reads, bytes: well over the largest file the builds take (524,288 bytes).
const CONTENT_MAX: u64 = 8 << 20;

/// The files at `paths`, read for the install flow, each named by its file name.
///
/// # Errors
/// The first that is a folder, too large, or cannot be read.
pub fn read_content(paths: &[PathBuf]) -> Result<Vec<ContentFile>, String> {
    paths
        .iter()
        .map(|p| {
            let name = p
                .file_name()
                .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned());
            match std::fs::metadata(p) {
                Ok(m) if m.is_dir() => Err(format!("{name} is a folder: drop the files in it")),
                Ok(m) if m.len() > CONTENT_MAX => Err(format!(
                    "{name} is {} bytes: no phone here takes a file that large",
                    m.len()
                )),
                _ => std::fs::read(p)
                    .map(|bytes| ContentFile::new(&name, bytes))
                    .map_err(|e| format!("Can't read {name}: {e}")),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_read_whole_a_folder_is_refused() {
        let scratch = ngfxe_testkit::scratch::TempDir::new("core-content").unwrap();
        let d = scratch.path();
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("tone.mid"), b"MThd").unwrap();
        let files = read_content(&[d.join("tone.mid")]).unwrap();
        assert_eq!(
            (files[0].name.as_str(), files[0].bytes.as_slice()),
            ("tone.mid", &b"MThd"[..])
        );
        let e = read_content(&[d.join("sub")]).unwrap_err();
        assert!(e.contains("is a folder"), "{e}");
        assert!(
            read_content(&[d.join("missing.jar")])
                .unwrap_err()
                .starts_with("Can't read missing.jar: ")
        );
    }
}
