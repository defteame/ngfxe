// SPDX-License-Identifier: MPL-2.0

//! The goldens: their rows by file, held against the walk's.

use super::*;

/// A golden's data rows.
pub(super) fn rows_of(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("file\t") && !l.trim().is_empty())
}

/// Golden lines per file (the first column).
fn by_file(text: &str) -> BTreeMap<String, Vec<String>> {
    let mut m: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for l in rows_of(text) {
        let f = l.split('\t').next().unwrap_or("").to_owned();
        m.entry(f).or_default().push(l.to_owned());
    }
    for v in m.values_mut() {
        v.sort();
    }
    m
}

pub(super) fn goldens() -> Goldens {
    Goldens {
        files: by_file(GOLDEN),
        images: by_file(IMAGES),
        nfp: by_file(NFP),
    }
}

/// Holds `got` (sorted lines) to the golden's lines for `file`, or records them.
pub(super) fn hold(
    k: &mut Checks,
    what: &str,
    record: &str,
    got: &[String],
    want: Option<&Vec<String>>,
) -> Result<(), Failed> {
    if golden::recording() {
        for l in got {
            record_line(record, l).map_err(fail)?;
        }
        return k.ok(&format!("{what}: recorded"), true);
    }
    let mut got = got.to_vec();
    got.sort();
    let want = want.cloned().unwrap_or_default();
    if got == want {
        return k.ok(what, true);
    }
    let missing: Vec<&String> = want.iter().filter(|l| !got.contains(l)).collect();
    let extra: Vec<&String> = got.iter().filter(|l| !want.contains(l)).collect();
    Err(fail(format!(
        "{what}: differs from the golden\n  got:  {extra:#?}\n  want: {missing:#?}"
    )))
}
