// SPDX-License-Identifier: MPL-2.0

//! [`SafePath`], the only path type a sink accepts. The rules apply identically on every host OS, so bundles are
//! platform-independent:
//!
//! 1. components come from names, never from an escaped `NodePath`; `.` and `..` become `%2E`, `%2E%2E`;
//! 2. C0 controls, DEL, `<>:"|?*\/` and `%` are percent-encoded (UTF-8 bytes, upper-case hex);
//! 3. trailing dots and spaces are percent-encoded;
//! 4. the first character of a Windows reserved device name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`,
//!    `LPT1`–`LPT9`, with or without an extension, any case) is percent-encoded: `CON.ini` → `%43ON.ini`;
//! 5. a component longer than 255 UTF-16 units keeps its first 200, then `~` and the first 8 hex digits of the
//!    SHA-256 of the whole component, then its extension.

use std::fmt;

use ngfxe_digest::{Hex, sha256};
use ngfxe_fw_core::Error;

/// A sanitised relative path: `/`-separated components, each safe on every host OS.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SafePath {
    comps: Vec<String>,
}

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
    "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn pct(out: &mut String, c: char) {
    let mut buf = [0u8; 4];
    for b in c.encode_utf8(&mut buf).bytes() {
        out.push_str(&format!("%{b:02X}"));
    }
}

/// Sanitises one component by the rules above.
#[must_use]
pub fn sanitize_component(c: &str) -> String {
    if c == "." || c == ".." {
        return "%2E".repeat(c.len());
    }
    let chars: Vec<char> = c.chars().collect();
    let keep = chars
        .iter()
        .rposition(|&ch| ch != '.' && ch != ' ')
        .map_or(0, |p| p.saturating_add(1));
    let mut out = String::with_capacity(c.len());
    for (i, &ch) in chars.iter().enumerate() {
        let bad = ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/' | '%');
        if bad || i >= keep {
            pct(&mut out, ch);
        } else {
            out.push(ch);
        }
    }
    if reserved(&out)
        && let Some(first) = out.chars().next()
    {
        let mut fixed = String::new();
        pct(&mut fixed, first);
        fixed.push_str(out.get(first.len_utf8()..).unwrap_or_default());
        out = fixed;
    }
    cut(out, c)
}

/// Whether a name's stem (up to its first dot) is a Windows reserved device name.
fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem))
}

/// `out` cut to 255 UTF-16 units by rule 5, the hash taken of `whole`.
fn cut(out: String, whole: &str) -> String {
    if out.encode_utf16().count() <= 255 {
        return out;
    }
    let digest = sha256(whole.as_bytes());
    let tag = Hex(digest.get(..4).unwrap_or_default()).to_string();
    let ext = out
        .rfind('.')
        .and_then(|p| out.get(p..))
        .filter(|e| e.encode_utf16().count() <= 16)
        .unwrap_or_default();
    let mut units = 0usize;
    let head: String = out
        .chars()
        .take_while(|ch| {
            units = units.saturating_add(ch.len_utf16());
            units <= 200
        })
        .collect();
    format!("{head}~{tag}{ext}")
}

/// `name` as a file name on every host OS, replaced where [`sanitize_component`] encodes: a forbidden character becomes
/// `_`, leading and trailing dots and spaces go, a reserved device name gets a leading `_`, and a long name is cut by
/// rule 5. `None` when nothing is left.
#[must_use]
pub fn file_name(name: &str) -> Option<String> {
    let out: String = name
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/') {
                '_'
            } else {
                ch
            }
        })
        .collect();
    let out = out.trim_matches(['.', ' ']);
    if out.is_empty() {
        return None;
    }
    let out = if reserved(out) {
        format!("_{out}")
    } else {
        out.to_owned()
    };
    Some(cut(out, name))
}

impl SafePath {
    /// A path of `components`, each sanitised.
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for no components or an empty one.
    pub fn new<I, S>(components: I) -> Result<SafePath, Error>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let comps: Vec<String> = components
            .into_iter()
            .map(|c| {
                let c = c.as_ref();
                if c.is_empty() {
                    Err(Error::InvalidArg {
                        what: "an empty path component",
                    })
                } else {
                    Ok(sanitize_component(c))
                }
            })
            .collect::<Result<_, _>>()?;
        if comps.is_empty() {
            return Err(Error::InvalidArg { what: "an empty path" });
        }
        Ok(SafePath { comps })
    }

    /// The sanitised components.
    #[must_use]
    pub fn components(&self) -> &[String] {
        &self.comps
    }

    /// This path with one more (sanitised) component.
    #[must_use]
    pub fn join(&self, component: &str) -> SafePath {
        let mut comps = self.comps.clone();
        comps.push(sanitize_component(component));
        SafePath { comps }
    }

    /// This path with `suffix` appended to its last component (`.dup1`).
    #[must_use]
    pub fn with_suffix(&self, suffix: &str) -> SafePath {
        let mut comps = self.comps.clone();
        if let Some(last) = comps.last_mut() {
            let joined = format!("{last}{suffix}");
            *last = joined;
        }
        SafePath { comps }
    }
}

impl fmt::Display for SafePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.comps.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::{SafePath, file_name, sanitize_component};

    #[test]
    fn a_component_follows_the_five_rules() {
        assert_eq!(sanitize_component("plain.bin"), "plain.bin");
        assert_eq!(sanitize_component(".."), "%2E%2E");
        assert_eq!(
            sanitize_component("a<b>c:d\"e|f?g*h\\i%j"),
            "a%3Cb%3Ec%3Ad%22e%7Cf%3Fg%2Ah%5Ci%25j"
        );
        assert_eq!(sanitize_component("tab\there\u{7f}"), "tab%09here%7F");
        assert_eq!(sanitize_component("name. . "), "name%2E%20%2E%20");
        assert_eq!(sanitize_component("CON.ini"), "%43ON.ini");
        assert_eq!(sanitize_component("lpt9"), "%6Cpt9");
        assert_eq!(sanitize_component("console.ini"), "console.ini");
        assert_eq!(sanitize_component("é"), "é");
        let long = format!("{}.fls", "x".repeat(300));
        let s = sanitize_component(&long);
        assert!(s.encode_utf16().count() <= 255 && s.starts_with(&"x".repeat(200)) && s.ends_with(".fls"));
        assert_eq!(s.len(), 200 + 1 + 8 + 4);
        assert_ne!(sanitize_component(&format!("{}.fls", "y".repeat(300))), s);
    }

    #[test]
    fn a_file_name_replaces_what_a_component_encodes() {
        assert_eq!(file_name("flash:cpu").as_deref(), Some("flash_cpu"));
        assert_eq!(file_name("a/b\\c.bin").as_deref(), Some("a_b_c.bin"));
        assert_eq!(file_name("CON").as_deref(), Some("_CON"));
        assert_eq!(file_name("aux.bin").as_deref(), Some("_aux.bin"));
        assert_eq!(file_name("com1.TXT").as_deref(), Some("_com1.TXT"));
        assert_eq!(file_name("LPT9").as_deref(), Some("_LPT9"));
        assert_eq!(file_name("console.ini").as_deref(), Some("console.ini"));
        assert_eq!(file_name(" .name. . ").as_deref(), Some("name"));
        assert_eq!(file_name(""), None);
        assert_eq!(file_name(".."), None);
        assert_eq!(file_name(" . "), None);
        let long = format!("{}.fls", "x".repeat(300));
        let n = file_name(&long).unwrap();
        assert!(n.encode_utf16().count() <= 255 && n.starts_with(&"x".repeat(200)) && n.ends_with(".fls"));
        assert_eq!(n, sanitize_component(&long), "the same cut");
    }

    #[test]
    fn paths_join_and_suffix() {
        let p = SafePath::new(["a", "b?"]).unwrap();
        assert_eq!(p.to_string(), "a/b%3F");
        assert_eq!(p.join("..").to_string(), "a/b%3F/%2E%2E");
        assert_eq!(p.with_suffix(".dup1").to_string(), "a/b%3F.dup1");
        assert!(SafePath::new(Vec::<&str>::new()).is_err());
        assert!(SafePath::new(["a", ""]).is_err());
    }
}
