// SPDX-License-Identifier: MPL-2.0

//! What xtask's own generators share (`gen crates`, `gen products`, `gen env`, the catalog's, `clippy-conf`): a
//! generated block between its markers and a generated file held to what would be written — each written once. (The
//! generators that are their crates' pairs of tests, `crate::r#gen::pairs`, hold their files with
//! `ngfxe_testkit::generated`, which also spells an address for them.)
//!
//! **A generated block** is the part of a file a generator writes while a person writes the rest: the text between
//! two marker lines, which are comments of the file's kind ([`Block::markdown`], [`Block::rust`]). The begin marker
//! names the block and carries a note (the command that writes it); the end marker names the block. A marker is
//! matched whole, so a block named `web` is never taken for `web-packages`, and a file whose marker says something
//! else has no such block: the finding names the line to write.
//!
//! **A generated file** is held to its fresh text by [`write_or_check`]: equal, it is current; with `--check` a
//! difference is reported and nothing is written; otherwise the file is written. Each generator words its own lines
//! from the [`FileState`].

use std::ops::Range;
use std::path::Path;

use anyhow::{Context, Result};

/// A generated block of a file: its two markers.
pub(crate) struct Block {
    /// The begin marker, its line's end included: the block's text starts behind it.
    begin: String,
    /// The end marker: the block's text ends before it.
    end: String,
}

impl Block {
    /// The block `name` of a Markdown document, written by `cargo xtask <command>`:
    /// ``<!-- @generated begin <name>: `cargo xtask <command>` -->`` and `<!-- @generated end <name> -->`.
    pub(crate) fn markdown(name: &str, command: &str) -> Block {
        Block {
            begin: format!("<!-- @generated begin {name}: `cargo xtask {command}` -->\n"),
            end: format!("<!-- @generated end {name} -->"),
        }
    }

    /// The block `name` of a Rust source, its begin marker carrying `note`: `// @generated begin <name>: <note>` and
    /// `// @generated end <name>`.
    pub(crate) fn rust(name: &str, note: &str) -> Block {
        Block {
            begin: format!("// @generated begin {name}: {note}\n"),
            end: format!("// @generated end {name}"),
        }
    }

    /// Where the block's text is in `doc`: behind its begin marker's line, up to its end marker.
    ///
    /// # Errors
    /// A marker is not in `doc` (the text names it).
    pub(crate) fn find(&self, doc: &str) -> Result<Range<usize>, String> {
        let b = doc
            .find(&self.begin)
            .ok_or_else(|| format!("no `{}` marker", self.begin.trim_end()))?
            + self.begin.len();
        let e = doc[b..]
            .find(&self.end)
            .ok_or_else(|| format!("no `{}` marker", self.end))?
            + b;
        Ok(b..e)
    }

    /// `doc` with the block's text replaced by `body`.
    ///
    /// # Errors
    /// As [`Block::find`].
    pub(crate) fn splice(&self, doc: &str, body: &str) -> Result<String, String> {
        let at = self.find(doc)?;
        Ok(format!("{}{body}{}", &doc[..at.start], &doc[at.end..]))
    }
}

/// What [`write_or_check`] found, or did: the test kit's word for it (`ngfxe_testkit::generated::Outcome`), named
/// apart from validate's step outcome here.
pub(crate) use ngfxe_testkit::generated::Outcome as FileState;

/// Holds the generated file at `path` to `fresh` by the test kit's rule (`ngfxe_testkit::generated::hold_file`):
/// equal, nothing is done; with `check`, a difference is the answer and nothing is written; otherwise the file is
/// written, its folder made first.
///
/// # Errors
/// The folder cannot be made or the file cannot be written.
pub(crate) fn write_or_check(path: &Path, fresh: &str, check: bool) -> Result<FileState> {
    ngfxe_testkit::generated::hold_file(path, fresh, check).with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{Block, FileState, write_or_check};

    #[test]
    fn a_block_is_replaced_between_its_markers() {
        let b = Block::markdown("x", "gen it");
        let doc = "head\n<!-- @generated begin x: `cargo xtask gen it` -->\nold\n<!-- @generated end x -->\ntail\n";
        let fresh = b.splice(doc, "new\n").expect("markers");
        assert_eq!(
            fresh,
            "head\n<!-- @generated begin x: `cargo xtask gen it` -->\nnew\n<!-- @generated end x -->\ntail\n"
        );
        assert_eq!(b.splice(&fresh, "new\n").expect("markers"), fresh, "idempotent");
        assert_eq!(&fresh[b.find(&fresh).expect("markers")], "new\n");
        // another block, another command, a begin with no end behind it: no such block
        let no = |b: &Block, doc: &str| b.find(doc).expect_err("no block");
        assert_eq!(
            no(&Block::markdown("y", "gen it"), doc),
            "no `<!-- @generated begin y: `cargo xtask gen it` -->` marker"
        );
        assert!(no(&Block::markdown("x", "gen other"), doc).contains("gen other"));
        assert_eq!(
            no(&b, "<!-- @generated begin x: `cargo xtask gen it` -->\nno end"),
            "no `<!-- @generated end x -->` marker"
        );
        assert!(
            no(
                &b,
                "<!-- @generated end x -->\n<!-- @generated begin x: `cargo xtask gen it` -->\n"
            )
            .contains("end")
        );
    }

    /// A marker is matched whole: a block whose name begins another's is not taken for it, in either order.
    #[test]
    fn a_block_is_not_taken_for_one_its_name_begins() {
        let doc = "<!-- @generated begin web-packages: `cargo xtask gen crates` -->\np\n<!-- @generated end web-packages \
                   -->\n<!-- @generated begin web: `cargo xtask gen crates` -->\nw\n<!-- @generated end web -->\n";
        let text = |name: &str| &doc[Block::markdown(name, "gen crates").find(doc).expect("markers")];
        assert_eq!(text("web"), "w\n");
        assert_eq!(text("web-packages"), "p\n");
    }

    #[test]
    fn a_rust_block_carries_its_note() {
        let b = Block::rust("products", "written by a command; do not edit.");
        let lib = "//! x\n\n// @generated begin products: written by a command; do not edit.\nold\n// @generated end \
                   products\n\nstatic A: u8 = 0;\n";
        let fresh = b.splice(lib, "pub mod p;\n").expect("markers");
        assert_eq!(
            fresh,
            "//! x\n\n// @generated begin products: written by a command; do not edit.\npub mod p;\n// @generated end \
             products\n\nstatic A: u8 = 0;\n"
        );
        assert_eq!(
            b.find("// @generated begin products: another note\n// @generated end products\n")
                .expect_err("its note is part of the marker"),
            "no `// @generated begin products: written by a command; do not edit.` marker"
        );
    }

    #[test]
    fn a_file_is_held_to_its_fresh_text() {
        let dir = std::env::temp_dir().join(format!("ngfxe-xtask-gen-common-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("made").join("file.txt");
        // --check writes nothing: no file, then a file that differs
        assert_eq!(write_or_check(&path, "a\n", true).unwrap(), FileState::Missing);
        assert!(!path.exists());
        assert_eq!(write_or_check(&path, "a\n", false).unwrap(), FileState::Written);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n", "its folder was made");
        assert_eq!(write_or_check(&path, "a\n", false).unwrap(), FileState::Current);
        assert_eq!(write_or_check(&path, "a\n", true).unwrap(), FileState::Current);
        assert_eq!(write_or_check(&path, "b\n", true).unwrap(), FileState::Stale);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n", "--check left it");
        // a line ending is a difference: the tree's text files are LF (.gitattributes)
        assert_eq!(write_or_check(&path, "a\r\n", true).unwrap(), FileState::Stale);
        assert_eq!(write_or_check(&path, "b\n", false).unwrap(), FileState::Written);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "b\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
