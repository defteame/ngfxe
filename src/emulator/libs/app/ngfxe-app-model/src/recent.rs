// SPDX-License-Identifier: MPL-2.0

//! The launcher's memory, kept as `gui.toml` in the user's configuration folder and nothing more: the images opened
//! before (newest first, at most ten), the options a new phone starts with (the last used), and the generation of a new
//! phone's defaults they were last brought up to. A row `selected` reads and is dropped on the next write.
//!
//! A new phone's defaults have two generations ([`DEFAULTS`]): 1, the internet on with its options (through this
//! computer, pages not converted, direct connections, push-to-talk); 2, this computer's camera and microphone asked for
//! when the phone uses them, in place of the test card and the built-in sample. Last-used options from a file of an
//! earlier generation take each later one once, as read (the camera's and microphone's only where they still hold the
//! old default); what the person picks after is remembered. Last-used options with `internet = false` read as a phone's
//! options do ([`PhoneOptions::from_toml`]).

use serde::{Deserialize, Serialize};

use crate::options::PhoneOptions;

/// The cap on the recent list.
pub const RECENT_MAX: usize = 10;

/// The generation of a new phone's defaults: 1, the internet on by default; 2, the camera and microphone asked for when
/// the phone uses them.
pub const DEFAULTS: u32 = 2;

/// The launcher's memory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    /// The images opened, newest first.
    pub recent: Vec<String>,
    /// The options a phone without its own `options.toml` starts with.
    pub defaults: PhoneOptions,
    /// The generation [`Recent::defaults`] were brought up to ([`DEFAULTS`]; a file without it: 0).
    pub defaults_of: u32,
}

impl Default for Recent {
    /// Nothing opened yet, a new phone's defaults of this generation.
    fn default() -> Self {
        Recent {
            recent: Vec::new(),
            defaults: PhoneOptions::default(),
            defaults_of: DEFAULTS,
        }
    }
}

/// Two paths name one file: either slash; on Windows without regard to ASCII case.
#[must_use]
pub fn path_same(a: &str, b: &str, windows: bool) -> bool {
    let norm = |s: &str| -> String {
        s.chars()
            .map(|c| {
                let c = if c == '/' { '\\' } else { c };
                if windows { c.to_ascii_lowercase() } else { c }
            })
            .collect()
    };
    norm(a) == norm(b)
}

impl Recent {
    /// Forgets `path`.
    pub fn remove(&mut self, path: &str, windows: bool) {
        self.recent.retain(|p| !path_same(p, path, windows));
    }

    /// Whether `path` is listed.
    #[must_use]
    pub fn has(&self, path: &str, windows: bool) -> bool {
        self.recent.iter().any(|p| path_same(p, path, windows))
    }

    /// Puts `path` first, once, keeping at most [`RECENT_MAX`].
    pub fn add(&mut self, path: &str, windows: bool) {
        if path.is_empty() {
            return;
        }
        self.remove(path, windows);
        self.recent.truncate(RECENT_MAX - 1);
        self.recent.insert(0, path.to_owned());
    }

    /// The memory as `gui.toml` text.
    #[must_use]
    pub fn to_toml(&self) -> String {
        crate::toml_with_header("ngfxe: the launcher's recent phone images (it writes this file)", self)
    }

    /// The memory from `gui.toml` text; what does not read is forgotten (a launcher starts empty rather than refuse).
    #[must_use]
    pub fn from_toml(text: &str) -> Recent {
        // read as a table first, as `PhoneOptions::from_toml` reads `options.toml`, so the web core's module holds one
        // options reader, not two (about 30 KB of its code)
        let table = toml::from_str::<toml::Table>(text).ok();
        // options last used before a generation of the defaults: brought up to each, once
        let of = table
            .as_ref()
            .filter(|t| t.contains_key("defaults"))
            .map(|t| t.get("defaults_of").and_then(toml::Value::as_integer).unwrap_or(0));
        // the operator's internet off, while it was an option of its own
        let operator_off = table
            .as_ref()
            .and_then(|t| t.get("defaults")?.get("internet")?.as_bool())
            == Some(false);
        let mut r: Recent = table.and_then(|t| t.try_into().ok()).unwrap_or_default();
        if of.is_some_and(|g| g < 1) {
            r.defaults.take_internet_defaults();
        } else if operator_off {
            r.defaults.without_operator_internet();
        }
        if of.is_some_and(|g| g < 2) {
            r.defaults.take_media_defaults();
        }
        r.defaults_of = DEFAULTS;
        r.recent.retain(|p| !p.is_empty());
        r.recent.truncate(RECENT_MAX);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The recent list kept and read back, with the recorded numbers.
    #[test]
    fn newest_first_ten_at_most_and_a_round_trip() {
        let mut r = Recent::from_toml("");
        assert!(r.recent.is_empty());
        for i in 0..RECENT_MAX + 3 {
            r.add(&format!(r"C:\img\{i}.nor"), true);
        }
        assert_eq!(r.recent.len(), RECENT_MAX);
        assert_eq!(r.recent[0], r"C:\img\12.nor");
        r.add(r"C:\img\5.nor", true);
        assert_eq!(r.recent[0], r"C:\img\5.nor");
        assert_eq!(r.recent.len(), RECENT_MAX);
        r.remove(r"C:\img\12.nor", true);
        assert_eq!(r.recent.len(), RECENT_MAX - 1);
        r.defaults.scale = 5;
        r.defaults.sound = false;
        let back = Recent::from_toml(&r.to_toml());
        assert_eq!(back, r);
        assert!(path_same("C:/A/b.nor", r"C:\A\b.nor", true));
        assert!(!path_same("C:/A/b.nor", r"c:\a\B.nor", false));
        assert!(path_same("C:/A/b.nor", r"c:\a\B.nor", true));
        assert_eq!(Recent::from_toml("recent = 5"), Recent::default());
        // options last used before the internet was on by default take it once; picked after, they are kept
        let before = Recent::from_toml("[defaults]\ninternet = false\ninternet_host = false\nscale = 3\n");
        assert!(before.defaults.internet_host && before.defaults.poc && before.defaults.relay);
        assert_eq!(before.defaults.scale, 3);
        assert_eq!(before.defaults_of, DEFAULTS);
        let mut picked = before;
        picked.defaults.internet_host = false;
        assert_eq!(Recent::from_toml(&picked.to_toml()), picked);
        // options last used with `internet = false`: no internet beyond the operator, no push-to-talk
        let off =
            Recent::from_toml("defaults_of = 2\n[defaults]\ninternet = false\ninternet_host = true\npoc = true\n");
        assert!(!off.defaults.internet_host && !off.defaults.poc);
        let on = Recent::from_toml("defaults_of = 2\n[defaults]\ninternet = true\ninternet_host = true\npoc = true\n");
        assert!(on.defaults.internet_host && on.defaults.poc);
        // generation-1 options: the old defaults move once; a source the person chose stays; picked after, they are
        // kept
        let before = Recent::from_toml("defaults_of = 1\n[defaults]\ncamera = \"pattern\"\nmic_file = \"\"\n");
        assert_eq!(
            (before.defaults.camera, before.defaults.mic_file.as_str()),
            (crate::options::CameraChoice::Ask, crate::options::MIC_ASK)
        );
        let chose = Recent::from_toml("defaults_of = 1\n[defaults]\ncamera = \"live\"\nmic_file = \"none\"\n");
        assert_eq!(
            (chose.defaults.camera, chose.defaults.mic_file.as_str()),
            (crate::options::CameraChoice::Live, "none")
        );
        let mut picked = before;
        picked.defaults.camera = crate::options::CameraChoice::Pattern;
        picked.defaults.mic_file = crate::options::MicSource::Sample;
        assert_eq!(
            Recent::from_toml(&picked.to_toml()),
            picked,
            "a pick after the move is kept"
        );
        // a memory an older ngfxe wrote: its `selected` row is read past
        let old = Recent::from_toml("recent = ['a.nor']\nselected = 'a.nor'\n");
        assert_eq!(old.recent, ["a.nor"]);
        assert!(!old.to_toml().contains("selected"));
    }
}
