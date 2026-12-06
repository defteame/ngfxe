// SPDX-License-Identifier: MPL-2.0

//! A generated block between its markers, and a generated file held to what would be written.
//!
//! **A generated block** is the part of a page the tool writes while a person writes the rest: the text between
//! ``<!-- @generated begin <name>: `<command>` -->`` and `<!-- @generated end <name> -->`. A marker is matched whole, so
//! a block named `web` is never taken for `web-packages`.

use std::ops::Range;
use std::path::Path;

use anyhow::Result;
use ngfxe_host::files;

/// A generated block of a page: its two markers.
pub(crate) struct Block {
    /// The begin marker, its line's end included: the block's text starts behind it.
    begin: String,
    /// The end marker: the block's text ends before it.
    end: String,
}

impl Block {
    /// The block `name` of a Markdown page, written by `command`.
    pub(crate) fn markdown(name: &str, command: &str) -> Block {
        Block {
            begin: format!("<!-- @generated begin {name}: `{command}` -->\n"),
            end: format!("<!-- @generated end {name} -->"),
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

/// What [`write_or_check`] found, or did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileState {
    /// The file is the fresh text, byte for byte.
    Current,
    /// Checking: the file differs. Nothing was written.
    Stale,
    /// Checking: there is no such file. Nothing was written.
    Missing,
    /// Writing: the file differed or was missing, and was written.
    Written,
}

/// Holds the file at `path` to `fresh`: equal, nothing is done; with `check`, a difference is the answer and nothing
/// is written; otherwise the file is written whole, its folder made first.
///
/// # Errors
/// The folder cannot be made or the file cannot be written.
pub(crate) fn write_or_check(path: &Path, fresh: &str, check: bool) -> Result<FileState> {
    let on_disk = std::fs::read(path).ok();
    if on_disk.as_deref() == Some(fresh.as_bytes()) {
        return Ok(FileState::Current);
    }
    if check {
        return Ok(if on_disk.is_some() {
            FileState::Stale
        } else {
            FileState::Missing
        });
    }
    files::write_atomic(path, &files::sibling(path, ".tmp"), fresh.as_bytes())?;
    Ok(FileState::Written)
}

#[cfg(test)]
mod tests {
    use super::{Block, FileState, write_or_check};

    #[test]
    fn a_block_is_replaced_between_its_markers() {
        let b = Block::markdown("x", "gen it");
        let doc = "head\n<!-- @generated begin x: `gen it` -->\nold\n<!-- @generated end x -->\ntail\n";
        let fresh = b.splice(doc, "new\n").expect("markers");
        assert_eq!(
            fresh,
            "head\n<!-- @generated begin x: `gen it` -->\nnew\n<!-- @generated end x -->\ntail\n"
        );
        assert_eq!(b.splice(&fresh, "new\n").expect("markers"), fresh, "idempotent");
        let no = |b: &Block, doc: &str| b.find(doc).expect_err("no block");
        assert_eq!(
            no(&Block::markdown("y", "gen it"), doc),
            "no `<!-- @generated begin y: `gen it` -->` marker"
        );
        assert_eq!(
            no(&b, "<!-- @generated begin x: `gen it` -->\nno end"),
            "no `<!-- @generated end x -->` marker"
        );
    }

    #[test]
    fn a_block_is_not_taken_for_one_its_name_begins() {
        let doc = "<!-- @generated begin web-packages: `g` -->\np\n<!-- @generated end web-packages -->\n\
                   <!-- @generated begin web: `g` -->\nw\n<!-- @generated end web -->\n";
        let text = |name: &str| &doc[Block::markdown(name, "g").find(doc).expect("markers")];
        assert_eq!(text("web"), "w\n");
        assert_eq!(text("web-packages"), "p\n");
    }

    #[test]
    fn a_file_is_held_to_its_fresh_text() {
        let dir = ngfxe_testkit::scratch::TempDir::new("catalog-generated").expect("scratch");
        let path = dir.path().join("made").join("file.txt");
        assert_eq!(write_or_check(&path, "a\n", true).unwrap(), FileState::Missing);
        assert!(!path.exists());
        assert_eq!(write_or_check(&path, "a\n", false).unwrap(), FileState::Written);
        assert_eq!(write_or_check(&path, "a\n", true).unwrap(), FileState::Current);
        assert_eq!(write_or_check(&path, "b\n", true).unwrap(), FileState::Stale);
        assert_eq!(write_or_check(&path, "a\r\n", true).unwrap(), FileState::Stale);
    }
}
