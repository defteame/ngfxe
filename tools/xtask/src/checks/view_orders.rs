// SPDX-License-Identifier: MPL-2.0

//! `check-view-orders`: **every node names its views' byte order.** A view's order is its type, big-endian by default
//! (`View<B = Be32>`: the order every view had, so the code that predates orders reads unchanged). A node of another
//! order that built a view through a default would get a big-endian view without a word — every access then assembled
//! in the wrong order. So no node crate ([`SCOPE`]) builds a view through `View::new`, `View::with_space` or a
//! `View::with_geometry` whose order is left to inference (a field's or a parameter's default type would choose it):
//! each names its order where it builds one, `View::<Be32>::with_geometry(…)`, `View::<Le>::with_geometry(…)`.
//!
//! The scan reads the code alone, its comments and strings blanked ([`crate::util::lex::code_only`]); its self-test plants
//! each form it must and must not report.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;

use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;

/// `check-view-orders`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-view-orders", check, self_test);

/// The sources the check reads: every node crate's.
pub(crate) const SCOPE: &str = "src/emulator/libs/nodes/*/src/**";

/// The constructors whose order a default or an inference picks.
const UNNAMED: [&str; 3] = ["new", "with_space", "with_geometry"];

/// Whether `c` continues an identifier.
fn ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// Each view built with its order unnamed in the source `text`: `(line, the constructor)`; and how many name it.
pub(crate) fn scan(text: &str) -> (Vec<(usize, String)>, usize) {
    let (mut found, mut named) = (Vec::new(), 0);
    for (n, c) in util::lex::code_only(text).lines().enumerate() {
        let b = c.as_bytes();
        let mut from = 0;
        while let Some(k) = c[from..].find("View") {
            let at = from + k;
            from = at + 4;
            if at > 0 && ident(b[at - 1]) || b.get(at + 4).is_some_and(|&x| ident(x)) {
                continue; // `MediaView`, `ViewId`: another name
            }
            let Some(rest) = c[at + 4..].trim_start().strip_prefix("::") else {
                continue;
            };
            let rest = rest.trim_start();
            if rest.starts_with('<') {
                named += 1;
                continue;
            }
            let name: String = rest.bytes().take_while(|&x| ident(x)).map(char::from).collect();
            if UNNAMED.contains(&name.as_str()) {
                found.push((n + 1, format!("View::{name}")));
            }
        }
    }
    (found, named)
}

/// `cargo xtask check-view-orders` over the node crates' sources.
///
/// # Errors
/// git cannot list the tree, or a source cannot be read.
pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-view-orders");
    let files = util::tree::files_where(root, Source::Worktree, |p| p.ends_with(".rs") && glob_match(SCOPE, p))?;
    let crates: BTreeSet<&str> = files.iter().filter_map(|f| f.path.split('/').nth(4)).collect();
    let mut named = 0;
    for f in &files {
        let (hits, n) = scan(&String::from_utf8_lossy(&f.data));
        named += n;
        for (line, what) in hits {
            r.fail(format!(
                "{}:{line}: `{what}` builds a view with its order unnamed: name it (`View::<Le>::with_geometry(…)`)",
                f.path
            ));
        }
    }
    // the scan reads what it is meant to: the node crates, and the views built today naming their order
    if crates.len() < 2 || named < 4 {
        r.fail(format!(
            "{SCOPE}: {} node crate(s) read, {named} view(s) naming their order found: the scan reads no node's views",
            crates.len()
        ));
    }
    r.note(format!(
        "{} sources of {} node crates read; {named} views name their order",
        files.len(),
        crates.len()
    ));
    Ok(r)
}

/// The scan can fail: each unnamed construction planted is reported, at its line, and nothing else — not a comment, a
/// string, another name or a type.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-view-orders --self-test");
    let planted = "\
        let a = View::new(ViewId(0));\n\
        let b = View :: with_space(ViewId(1), AddrSpace::Io);\n\
        let c: View<Le> = View::with_geometry(ViewId(2), AddrSpace::Data, G);\n\
        let d = View::<Le>::with_geometry(ViewId(3), AddrSpace::Data, G);\n\
        let e = View::<Be32>::with_geometry(ViewId(4), AddrSpace::Io, G);\n\
        let f = MediaView::new(\"nor\", &held); // View::new( in a comment\n\
        let g = ViewId::new(5); let h = \"View::new(\";\n\
        fn k(v: &View) -> &View { v }\n\
        /* View::new(ViewId(6)) in a block comment */ let r = r#\"View::with_space(\"#;\n";
    let (found, named) = scan(planted);
    let want = [
        (1, "View::new".to_owned()),
        (2, "View::with_space".to_owned()),
        (3, "View::with_geometry".to_owned()),
    ];
    if found != want {
        r.fail(format!("found {found:?}, not {want:?}"));
    }
    if named != 2 {
        r.fail(format!("{named} views naming their order counted, not 2"));
    }
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_scan_reports_each_unnamed_construction_and_nothing_else() {
        let st = super::self_test();
        assert!(st.ok(), "{:?}", st.failures);
    }
}
