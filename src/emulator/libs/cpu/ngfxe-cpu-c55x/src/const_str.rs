// SPDX-License-Identifier: MPL-2.0

//! String tests usable in a `const` context, byte by byte, for the per-row tables built at compile time from the
//! decoder's patterns and syntax templates.

/// Whether `a` is `b`.
pub(crate) const fn eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether `s` starts with `p`.
pub(crate) const fn starts(s: &str, p: &str) -> bool {
    let (s, p) = (s.as_bytes(), p.as_bytes());
    if s.len() < p.len() {
        return false;
    }
    let mut i = 0;
    while i < p.len() {
        if s[i] != p[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether `s` contains `p`.
pub(crate) const fn contains(s: &str, p: &str) -> bool {
    let (sb, pb) = (s.as_bytes(), p.as_bytes());
    if sb.len() < pb.len() {
        return false;
    }
    let mut at = 0;
    while at + pb.len() <= sb.len() {
        let mut i = 0;
        while i < pb.len() && sb[at + i] == pb[i] {
            i += 1;
        }
        if i == pb.len() {
            return true;
        }
        at += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{contains, eq, starts};

    /// The `const` tests agree with `str`'s equality, prefix and substring tests, over the edges (empty, longer, the
    /// last place) and the templates the tables ask about.
    #[test]
    fn the_const_tests_are_strs() {
        let words = [
            "",
            "R",
            "RPT",
            "RPTB",
            "RPTCC",
            "MOV {s}, {m}, {n}",
            ":: MOV HI(",
            "MOV {M}, SP",
            "dbl({M})",
            "AADD {K}, SP",
            "0100011E kkkk0000",
            "::",
            "SP",
        ];
        for a in words {
            for b in words {
                assert_eq!(eq(a, b), a == b, "{a:?} {b:?}");
                assert_eq!(starts(a, b), a.starts_with(b), "{a:?} {b:?}");
                assert_eq!(contains(a, b), a.contains(b), "{a:?} {b:?}");
            }
        }
    }
}
