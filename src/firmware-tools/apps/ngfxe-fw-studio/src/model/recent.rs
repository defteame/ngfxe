// SPDX-License-Identifier: MPL-2.0

//! The recent inputs: the host paths the native studio opened, newest first, at most [`RECENT_MAX`], kept in
//! `<config>/ngfxe/studio/studio.json` (private, on this computer only). Never kept: a reveal, key material, a byte of
//! any node, a node id. The view's preferences are the page's, in its storage. A damaged or newer file is not an error:
//! the list starts empty.

use serde::{Deserialize, Serialize};

/// At most this many recent inputs.
pub const RECENT_MAX: usize = 10;

/// The file the native host keeps, under the studio's configuration folder.
pub const FILE: &str = "studio.json";

/// The recent inputs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    /// Host paths, newest first (private).
    pub recent: Vec<String>,
}

impl Recent {
    /// The list from its stored text; empty when there is none or it does not parse.
    #[must_use]
    pub fn from_text(text: Option<&str>) -> Recent {
        let mut r: Recent = text.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
        r.recent.retain(|p| !p.is_empty());
        r.recent.truncate(RECENT_MAX);
        r
    }

    /// Its stored text.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).unwrap_or_default();
        s.push('\n');
        s
    }

    /// Puts `path` at the front; whether the list changed.
    pub fn touch(&mut self, path: &str) -> bool {
        if self.recent.first().map(String::as_str) == Some(path) {
            return false;
        }
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_owned());
        self.recent.truncate(RECENT_MAX);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_keeps_ten_newest_first_and_survives_damage() {
        let mut r = Recent::default();
        for i in 0..12 {
            assert!(r.touch(&format!("f{i}.nor")));
        }
        assert!(r.touch("f5.nor"));
        assert!(!r.touch("f5.nor"), "already first");
        assert_eq!(r.recent.len(), RECENT_MAX);
        assert_eq!(r.recent[0], "f5.nor");
        let back = Recent::from_text(Some(&r.to_text()));
        assert_eq!(back, r);
        assert!(!r.to_text().contains("reveal"), "nothing but the list");
        assert_eq!(Recent::from_text(Some("{not json")), Recent::default());
        assert_eq!(Recent::from_text(None), Recent::default());
        let odd = Recent::from_text(Some(r#"{"recent": ["a", ""], "extra": 1}"#));
        assert_eq!(odd.recent, ["a"], "unknown keys ignored, an empty path dropped");
    }
}
