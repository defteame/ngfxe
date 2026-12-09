// SPDX-License-Identifier: MPL-2.0

//! Where each phone's files were last saved to, on disk: [`FILE`] in the configuration folder, a folder by the phone
//! instance's own folder name. A preference of the app's, kept out of the phone's folder, which travels when the phone is
//! exported. A missing file, or one that does not read, remembers nothing.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::native::folders::write_atomic;

/// The file's name in the configuration folder.
pub const FILE: &str = "saves.toml";

/// The file's shape.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct SavesFile {
    /// The folder each phone's files went to last.
    #[serde(default)]
    folders: BTreeMap<String, PathBuf>,
}

fn all(config: &Path) -> SavesFile {
    std::fs::read_to_string(config.join(FILE))
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

/// The folder the files of the phone `slug` went to last, where it is still there.
#[must_use]
pub fn read(config: &Path, slug: &str) -> Option<PathBuf> {
    all(config).folders.remove(slug).filter(|d| d.is_dir())
}

/// Keeps `folder` as the one the files of the phone `slug` went to last, in the configuration folder `config`.
///
/// # Errors
/// The host's; the message names the file.
pub fn save(config: &Path, slug: &str, folder: &Path) -> Result<(), String> {
    let mut f = all(config);
    if f.folders.get(slug).is_some_and(|d| d == folder) {
        return Ok(());
    }
    f.folders.insert(slug.to_owned(), folder.to_owned());
    let text = format!(
        "# ngfxe: the folder each phone's files were last saved to (Phone content). The app writes this file.\n{}",
        toml::to_string(&f).map_err(|e| e.to_string())?
    );
    write_atomic(&config.join(FILE), text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ngfxe_testkit::scratch::TempDir;

    #[test]
    fn each_phone_has_its_own_folder_while_it_is_there() {
        let dir = TempDir::new("saves-file").unwrap();
        let (config, photos) = (dir.path().join("config"), dir.path().join("photos"));
        std::fs::create_dir_all(&config).unwrap();
        std::fs::create_dir_all(&photos).unwrap();
        assert_eq!(read(&config, "a"), None);
        save(&config, "a", &photos).unwrap();
        save(&config, "b", &dir.path().join("gone")).unwrap();
        assert_eq!((read(&config, "a"), read(&config, "b")), (Some(photos), None));
        write_atomic(&config.join(FILE), b"folders = 3").unwrap();
        assert_eq!(read(&config, "a"), None, "a file that does not read remembers nothing");
    }
}
