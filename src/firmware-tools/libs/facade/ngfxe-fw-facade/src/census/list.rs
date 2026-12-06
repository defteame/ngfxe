// SPDX-License-Identifier: MPL-2.0

//! An archive listed, not read: the files a zip's directory names, with the size and CRC-32 the directory states, for a
//! library too large or too slow to walk (its packages are then recorded as `listed`).
//!
//! Only the archive's end record and its central directory are read (a seek to the end of the file and a few
//! kilobytes to a few megabytes); no member's data is touched, nothing is decompressed, and a member that is itself
//! an archive is not opened.

use ngfxe_fmt_archive::zip::read_directory;
use ngfxe_fw_core::{Error, Limits, NodeId};

use crate::Session;

/// One file of an archive, as its directory lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its path inside the archive, `/`-separated.
    pub name: String,
    /// Its uncompressed size.
    pub size: u64,
    /// Its CRC-32.
    pub crc32: u32,
    /// Its date as the directory states it: `YYYY-MM-DD`; empty when the fields are not a date.
    pub date: String,
}

/// A DOS date word as `YYYY-MM-DD`; empty for a month or a day out of range.
fn dos_date(date: u16) -> String {
    let (y, m, d) = (
        1980u32.saturating_add(u32::from(date >> 9)),
        (date >> 5) & 0xF,
        date & 0x1F,
    );
    if (1..=12).contains(&m) && (1..=31).contains(&d) {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        String::new()
    }
}

/// The files of the zip at `node` of `s`, in its directory's order, sorted by name; the directory read under the
/// caller's `limits`.
///
/// # Errors
/// [`Error::InvalidArg`] for a node without bytes; what reading the directory fails with (a file that is not a zip,
/// a cut download without its end record).
pub fn archive_directory(s: &Session, node: NodeId, limits: &Limits) -> Result<Vec<Listed>, Error> {
    let src = s.node(node)?.source.clone().ok_or(Error::InvalidArg {
        what: "a node without bytes (a directory or a set view)",
    })?;
    let dir = read_directory(&src, limits)?;
    let mut out: Vec<Listed> = dir
        .members
        .iter()
        .filter(|m| !m.is_dir())
        .map(|m| Listed {
            name: m.name.to_string().replace('\\', "/"),
            size: m.size,
            crc32: m.crc32,
            date: dos_date(m.dos_date_time.0),
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::dos_date;

    #[test]
    fn a_dos_date_word_reads_as_a_date() {
        // 2019-03-10: (2019 - 1980) << 9 | 3 << 5 | 10
        assert_eq!(dos_date((39 << 9) | (3 << 5) | 10), "2019-03-10");
        assert_eq!(dos_date(0), "", "month and day zero are no date");
        assert_eq!(dos_date((1 << 9) | (13 << 5) | 1), "");
    }
}
