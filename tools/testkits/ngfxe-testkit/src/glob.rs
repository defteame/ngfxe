// SPDX-License-Identifier: MPL-2.0

//! Glob matching on `/`-separated paths, segment by segment: `*` matches any run of bytes within one segment, `?` one
//! byte within it, and `**`, standing as a whole segment, any number of whole segments, none included (`a/**`
//! matches `a` and everything under it). A `**` inside a segment is two `*`s, so it never crosses a `/`. xtask's
//! checks match repository paths by it (their scopes, exemptions and file lists), the A/B the paths of its run root
//! (a golden move's `GLOB`).

/// Whether `path` matches `pattern`, both `/`-separated.
#[must_use]
pub fn glob_match(pattern: &str, path: &str) -> bool {
    fn seg_match(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => seg_match(&p[1..], s) || (!s.is_empty() && seg_match(p, &s[1..])),
            (Some(b'?'), Some(_)) => seg_match(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => seg_match(&p[1..], &s[1..]),
            _ => false,
        }
    }
    fn parts_match(p: &[&str], s: &[&str]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(&"**") => (0..=s.len()).any(|i| parts_match(&p[1..], &s[i..])),
            Some(seg) => !s.is_empty() && seg_match(seg.as_bytes(), s[0].as_bytes()) && parts_match(&p[1..], &s[1..]),
        }
    }
    let p: Vec<&str> = pattern.split('/').collect();
    let s: Vec<&str> = path.split('/').collect();
    parts_match(&p, &s)
}

#[cfg(test)]
mod tests {
    use super::glob_match;

    #[test]
    fn repository_paths() {
        assert!(glob_match("docs/**", "docs/a/b.md"));
        assert!(glob_match("docs/**", "docs/x"));
        assert!(glob_match("docs/**", "docs"), "`**` spans no segment too");
        assert!(glob_match("**/*.md", "a/b/c.md"));
        assert!(glob_match("**/*.md", "c.md"));
        assert!(glob_match(
            "src/*/libs/*/*/src/**",
            "src/emulator/libs/core/ngfxe-emu-core/src/lib.rs"
        ));
        assert!(!glob_match(
            "src/*/libs/*/*/src/**",
            "src/emulator/libs/core/ngfxe-emu-core/tests/a.rs"
        ));
        assert!(glob_match("docs/x/*/generated/**", "docs/x/nfw/generated/x.tsv"));
        assert!(!glob_match("docs/*.md", "docs/a/b.md"));
        assert!(glob_match("LICENSE", "LICENSE"));
        assert!(!glob_match("LICENSE", "LICENSES"));
    }

    #[test]
    fn run_root_paths() {
        assert!(glob_match("boot/*/s-*.snap", "boot/build-a/s-25000000.snap"));
        assert!(!glob_match("boot/*/s-*.snap", "boot/build-a/boot.out"));
        assert!(
            !glob_match("boot/*.snap", "boot/build-a/s.snap"),
            "`*` stays in its segment"
        );
        assert!(glob_match(
            "scenarios/**/run.out",
            "scenarios/call-in/build-a/phase1/run.out"
        ));
        assert!(glob_match("**", "anything/at/all"));
        assert!(glob_match("dr4t/build-?/s.dr4t", "dr4t/build-a/s.dr4t"));
        assert!(!glob_match("dr4t/build-?/s.dr4t", "dr4t/build-/a/s.dr4t"));
    }

    #[test]
    fn a_double_star_is_whole_segments() {
        assert!(glob_match("a/**/b", "a/b"));
        assert!(glob_match("a/**/b", "a/x/y/b"));
        assert!(!glob_match("a/**/b", "a/xb"), "the segment after `**` starts a segment");
        assert!(!glob_match("**/run.out", "scenarios/x/prerun.out"));
        assert!(!glob_match("a/**", "ab/c"));
        assert!(
            glob_match("boot/**.snap", "boot/s.snap"),
            "inside a segment it is two `*`s"
        );
        assert!(!glob_match("boot/**.snap", "boot/a/s.snap"));
    }
}
