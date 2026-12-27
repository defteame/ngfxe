// SPDX-License-Identifier: MPL-2.0

//! Content picked or dropped for the phone, read from the host's files (*Install content…*; the desktop app's native
//! core reads them by these rules; the picker's names are the app model's `content::offered`): each file read whole for
//! the install flow, a folder refused, and a file far over the largest a build takes refused.

use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use ngfxe_app_model::content::ContentFile;

/// The largest file Install content reads, bytes: well over the largest file the builds take (524,288 bytes).
const CONTENT_MAX: u64 = 8 << 20;

/// The files at `paths`, read for the install flow, each named by its file name and with its date.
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
            let about = std::fs::metadata(p);
            let changed = about.as_ref().ok().and_then(|m| m.modified().ok());
            let modified = changed
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| u64::try_from(d.as_millis()).ok());
            match about {
                Ok(m) if m.is_dir() => Err(format!("{name} is a folder: drop the files in it")),
                Ok(m) if m.len() > CONTENT_MAX => Err(format!(
                    "{name} is {} bytes: no phone here takes a file that large",
                    m.len()
                )),
                _ => std::fs::read(p)
                    .map(|bytes| ContentFile::new(&name, bytes).dated(modified))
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
        // written just now: in this century, whatever the clock says
        assert!(files[0].modified.is_some_and(|ms| ms > 946_684_800_000));
        let e = read_content(&[d.join("sub")]).unwrap_err();
        assert!(e.contains("is a folder"), "{e}");
        assert!(
            read_content(&[d.join("missing.jar")])
                .unwrap_err()
                .starts_with("Can't read missing.jar: ")
        );
    }
}
