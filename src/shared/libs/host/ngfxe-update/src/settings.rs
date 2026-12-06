// SPDX-License-Identifier: MPL-2.0

//! What the update keeps between starts, in the program's configuration folder (`update.json`): whether it asks
//! GitHub at all (on unless the person turns it off), the version whose notice the person put off, the version just
//! updated to (until the page has said so once), a swap that failed at a start (until the page has said why), and the
//! last checks' outcomes: the log a check that fails writes instead of telling the person. A field the file holds
//! beyond these (one an older build wrote) is ignored, never a reason to read the defaults.

use std::path::Path;

use ngfxe_host::files::{self, AtomicError};

use serde::{Deserialize, Serialize};

/// The file's name.
pub const FILE: &str = "update.json";
/// The outcomes kept in the log.
pub const LOG_LINES: usize = 20;

fn yes() -> bool {
    true
}

/// The settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Whether the program asks GitHub for new versions.
    #[serde(default = "yes")]
    pub check: bool,
    /// The version whose notice was put off (*Later*).
    #[serde(default)]
    pub dismissed: Option<String>,
    /// The version the program was just updated to, until the page has said so.
    #[serde(default)]
    pub updated: Option<String>,
    /// Why a swap at a start failed, until the page has said so.
    #[serde(default)]
    pub failed: Option<String>,
    /// The last checks' and updates' outcomes, newest last.
    #[serde(default)]
    pub log: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            check: true,
            dismissed: None,
            updated: None,
            failed: None,
            log: Vec::new(),
        }
    }
}

impl Settings {
    /// The file at `path`: the defaults where there is none or it does not read.
    #[must_use]
    pub fn load(path: &Path) -> Settings {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Written to `path` whole through the atomic write (`ngfxe_host::files::write_atomic`, through the sibling
    /// `update.json.tmp`).
    ///
    /// # Errors
    /// The step that failed, where, and the system's error.
    pub fn save(&self, path: &Path) -> Result<(), AtomicError> {
        let json = serde_json::to_vec_pretty(self).unwrap_or_default();
        files::write_atomic(path, &files::sibling(path, ".tmp"), &json)
    }

    /// A line in the log, stamped with the seconds since 1970 (UTC); the oldest dropped past [`LOG_LINES`].
    pub fn note(&mut self, line: &str) {
        let now = ngfxe_host::clock::unix_now().unwrap_or(0);
        self.log.push(format!("{now} {line}"));
        let over = self.log.len().saturating_sub(LOG_LINES);
        self.log.drain(..over);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_is_on_unless_turned_off_and_the_file_round_trips() {
        let d = ngfxe_testkit::scratch::TempDir::new("update-settings").unwrap();
        let path = d.path().join("config").join(FILE);
        assert!(Settings::load(&path).check, "no file: on");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{}").unwrap();
        assert!(Settings::load(&path).check, "a file without the field: on");
        // a field an older build wrote: ignored, the rest read
        std::fs::write(&path, br#"{"check": false, "privacy": false, "dismissed": "0.1.3"}"#).unwrap();
        let older = Settings::load(&path);
        assert!(!older.check, "the file read, its unknown field ignored");
        assert_eq!(older.dismissed.as_deref(), Some("0.1.3"));
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let mut s = Settings {
            check: false,
            dismissed: Some("0.1.3".to_owned()),
            ..Settings::default()
        };
        for i in 0..30 {
            s.note(&format!("line {i}"));
        }
        assert_eq!(s.log.len(), LOG_LINES);
        assert!(s.log.last().unwrap().ends_with("line 29"));
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
    }
}
