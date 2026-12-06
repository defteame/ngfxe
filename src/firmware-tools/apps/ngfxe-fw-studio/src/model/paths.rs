// SPDX-License-Identifier: MPL-2.0

//! VFS paths as the studio needs them (the grammar is `ngfxe-fw-vfs`'s `path` module's): a node's
//! ancestors — the nodes whose children lead to it, split at the descents (`!/`, `![id]/`) and the segment slashes
//! after its root, `!!` being a literal `!` — and deep links, `ngfxe-fw-studio PATH[#NodePath]`.

/// The paths of the nodes above `target` below and including `root` (the root's own path, which may itself contain
/// slashes and backslashes: a host path), outermost first. Empty when `target` does not start with `root`.
#[must_use]
pub fn ancestors(root: &str, target: &str) -> Vec<String> {
    let Some(rest) = target.strip_prefix(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b.get(i) {
            Some(b'!') if b.get(i + 1) == Some(&b'!') => i += 2,
            Some(b'!') => {
                // a descent: `!/` or `![id]/`; the node before it is an ancestor
                out.push(format!("{root}{}", rest.get(..i).unwrap_or_default()));
                let close = if b.get(i + 1) == Some(&b'[') {
                    rest.get(i..).and_then(|s| s.find("]/")).map(|k| i + k + 2)
                } else {
                    Some(i + 2)
                };
                i = close.unwrap_or(b.len());
            }
            Some(b'/') => {
                out.push(format!("{root}{}", rest.get(..i).unwrap_or_default()));
                i += 1;
            }
            _ => i += 1,
        }
    }
    // the root first, once
    if out.first().map(String::as_str) != Some(root) {
        out.insert(0, root.to_owned());
    }
    out.dedup();
    out.retain(|p| p != target);
    out
}

/// The last segment of a VFS path (an entry's name, or a view such as `@is`); a root's host path gives its file name.
#[must_use]
pub fn last_segment(path: &str) -> &str {
    path.rsplit(['/', '\\', '!']).find(|s| !s.is_empty()).unwrap_or(path)
}

/// A deep link: the host file to open and, after `#`, the node to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLink {
    /// The host file.
    pub file: String,
    /// The node: a VFS path inside the file — relative (`!/@overlay!/Disk1`, `/@view`) or whole.
    pub node: Option<String>,
}

impl DeepLink {
    /// `PATH[#NodePath]` (the first `#` splits; a path with a `#` of its own needs its node after another `#`).
    #[must_use]
    pub fn parse(arg: &str) -> DeepLink {
        match arg.split_once('#') {
            Some((f, n)) if !n.is_empty() => DeepLink {
                file: f.to_owned(),
                node: Some(n.to_owned()),
            },
            Some((f, _)) => DeepLink {
                file: f.to_owned(),
                node: None,
            },
            None => DeepLink {
                file: arg.to_owned(),
                node: None,
            },
        }
    }

    /// The node's whole path once the file is open as the root `root`.
    #[must_use]
    pub fn target(&self, root: &str) -> Option<String> {
        let n = self.node.as_deref()?;
        Some(if n.starts_with(root) {
            n.to_owned()
        } else if n.starts_with('!') || n.starts_with('/') {
            format!("{root}{n}")
        } else {
            // a bare inner path: a descent into the root's interpretation
            format!("{root}!/{n}")
        })
    }
}

/// A byte count for people: `512 B`, `1.5 KiB`, `16.0 MiB`, in whole tenths, a half rounded up. The page's `human`
/// says the same; `tests/human-sizes.json` holds both.
#[must_use]
pub fn human(n: u64) -> String {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let n = u128::from(n);
    let mut unit = 1024_u128;
    let mut u = 0;
    while n >= unit * 1024 && u + 1 < UNITS.len() {
        unit *= 1024;
        u += 1;
    }
    let tenths = (n * 10 + unit / 2) / unit;
    format!(
        "{}.{} {}",
        tenths / 10,
        tenths % 10,
        UNITS.get(u).copied().unwrap_or("TiB")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestors_split_at_descents_and_slashes_after_the_root() {
        let root = r"D:\f\in stall!!er.exe";
        let t = format!("{root}!/@overlay!/Disk1/@is/rh!!20.bin");
        assert_eq!(
            ancestors(root, &t),
            vec![
                root.to_owned(),
                format!("{root}!/@overlay"),
                format!("{root}!/@overlay!/Disk1"),
                format!("{root}!/@overlay!/Disk1/@is"),
            ]
        );
        // a forced interpretation, and a POSIX root with slashes of its own
        let root = "/home/u/x.zip";
        let t = format!("{root}![archive.zip]/a/b");
        assert_eq!(
            ancestors(root, &t),
            vec![root.to_owned(), format!("{root}![archive.zip]/a")]
        );
        assert_eq!(ancestors(root, root), Vec::<String>::new());
        assert!(ancestors("other", &t).is_empty());
    }

    #[test]
    fn deep_links_name_a_file_and_a_node() {
        let d = DeepLink::parse(r"C:\dies\final.nor#!/x");
        assert_eq!(d.file, r"C:\dies\final.nor");
        assert_eq!(d.target(r"C:\dies\final.nor").as_deref(), Some(r"C:\dies\final.nor!/x"));
        assert_eq!(DeepLink::parse("a.exe").node, None);
        assert_eq!(DeepLink::parse("a.exe#").node, None);
        let d = DeepLink::parse("a.exe#a.exe!/@overlay");
        assert_eq!(d.target("a.exe").as_deref(), Some("a.exe!/@overlay"));
        let d = DeepLink::parse("a.exe#Disk1/x");
        assert_eq!(d.target("a.exe").as_deref(), Some("a.exe!/Disk1/x"));
    }

    #[test]
    fn sizes_say_the_shared_vectors() {
        let cases: Vec<(u64, String)> =
            serde_json::from_str(include_str!("../../tests/human-sizes.json")).expect("the vectors read");
        assert!(!cases.is_empty());
        for (n, words) in cases {
            assert_eq!(human(n), words, "{n} bytes");
        }
    }
}
