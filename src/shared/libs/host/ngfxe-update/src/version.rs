// SPDX-License-Identifier: MPL-2.0

//! A release's version as SemVer 2.0.0 writes it (`X.Y.Z`, then `-` and the pre-release's dot-separated identifiers;
//! build metadata after `+` read and ignored, as precedence ignores it), and its precedence (§11): the three numbers
//! in turn, a release above its own pre-releases, the identifiers one by one (numbers numerically and below words,
//! words by their bytes), a shorter list below a longer one it begins. A release's tag is `vX.Y.Z`.
//!
//! Written here rather than with the `semver` crate, which keeps build metadata in `Display` and `Ord`.

use std::cmp::Ordering;
use std::fmt;

/// A version.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

/// A number as SemVer writes one: digits, no leading zero but `0` itself.
fn number(t: &str) -> Option<u64> {
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) || (t.len() > 1 && t.starts_with('0')) {
        return None;
    }
    t.parse().ok()
}

impl Version {
    /// `text` as a version, or `None` when it is not one.
    #[must_use]
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.split_once('+').map_or(text, |(v, _)| v);
        let (core, pre) = match text.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (text, None),
        };
        let mut parts = core.split('.');
        let mut n = [0u64; 3];
        for slot in &mut n {
            *slot = number(parts.next()?)?;
        }
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => {
                let ids: Vec<String> = p.split('.').map(str::to_owned).collect();
                let ok = |id: &String| {
                    !id.is_empty()
                        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        && (!id.bytes().all(|b| b.is_ascii_digit()) || number(id).is_some())
                };
                if !ids.iter().all(ok) {
                    return None;
                }
                ids
            }
        };
        Some(Version { core: n, pre })
    }

    /// A release's tag (`vX.Y.Z`, the repository's) as its version; `None` for any other name.
    #[must_use]
    pub fn of_tag(tag: &str) -> Option<Version> {
        tag.strip_prefix('v').and_then(Version::parse)
    }

    /// Whether it is a release (no pre-release identifiers).
    #[must_use]
    pub fn is_release(&self) -> bool {
        self.pre.is_empty()
    }

    /// Its three numbers, `X.Y.Z`.
    #[must_use]
    pub fn core(&self) -> [u64; 3] {
        self.core
    }

    /// The release's tag (`vX.Y.Z…`).
    #[must_use]
    pub fn tag(&self) -> String {
        format!("v{self}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.core[0], self.core[1], self.core[2])?;
        if !self.pre.is_empty() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Version) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = match (number(a), number(b)) {
                            (Some(x), Some(y)) => x.cmp(&y),
                            (Some(_), None) => Ordering::Less,
                            (None, Some(_)) => Ordering::Greater,
                            (None, None) => a.cmp(b),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(t: &str) -> Version {
        Version::parse(t).unwrap()
    }

    #[test]
    fn versions_parse_as_semver_writes_them() {
        assert_eq!(v("0.1.3").to_string(), "0.1.3");
        assert_eq!(v("1.0.0-rc.1").to_string(), "1.0.0-rc.1");
        assert_eq!(v("1.0.0+build.5").to_string(), "1.0.0");
        assert_eq!(Version::of_tag("v0.1.2"), Some(v("0.1.2")));
        assert!(v("0.1.2").is_release());
        assert!(!v("0.1.3-dev.4").is_release());
        assert_eq!(v("10.20.3-rc.1").core(), [10, 20, 3]);
        assert_eq!(v("0.1.2").tag(), "v0.1.2");
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "01.2.3",
            "1.02.3",
            "1.2.3-",
            "1.2.3-a..b",
            "1.2.3-01",
            "a.b.c",
            "1.2.-3",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Version::of_tag("0.1.2"), None);
        assert_eq!(Version::of_tag("release-0.1.2"), None);
    }

    #[test]
    fn precedence_is_semvers() {
        // SemVer 2.0.0 §11's own example, in order
        let order = [
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.1.0",
            "2.0.0",
        ];
        for w in order.windows(2) {
            assert!(v(w[0]) < v(w[1]), "{} < {}", w[0], w[1]);
        }
        assert!(v("0.1.10") > v("0.1.9"), "numbers compare as numbers");
        assert!(v("0.1.3") > v("0.1.2"));
        assert_eq!(v("0.1.2").cmp(&v("0.1.2+x")), Ordering::Equal);
        // a build of main sorts above the release before it, below the next
        assert!(v("0.1.3-dev.900") > v("0.1.2"));
        assert!(v("0.1.3-dev.900") < v("0.1.3"));
    }
}
