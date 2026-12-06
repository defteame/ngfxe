// SPDX-License-Identifier: MPL-2.0

//! The negative controls: a `--plant` parsed, and the difference put into B's tree.

use super::*;

impl Plant {
    /// Parses `snap:REL:FILE:SECTION:OFFSET` or `swap:REL:FILE:LINE`.
    ///
    /// # Errors
    ///
    /// Anything else.
    pub fn parse(s: &str) -> Result<Plant, Error> {
        let bad = |why: &str| Error::Usage(format!("--plant `{s}`: {why}"));
        let parts: Vec<&str> = s.split(':').collect();
        match parts.as_slice() {
            ["snap", rel, file, section, offset] => Ok(Plant::Snap {
                rel: PathBuf::from(rel),
                file: PathBuf::from(file),
                section: (*section).to_owned(),
                offset: ngfxe_emu_spec::count::parse_count_all(offset).ok_or_else(|| bad("OFFSET is a count"))?,
            }),
            ["swap", rel, file, line] => Ok(Plant::Swap {
                rel: PathBuf::from(rel),
                file: PathBuf::from(file),
                line: line
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| bad("LINE counts from 1"))?,
            }),
            _ => Err(bad("snap:REL:FILE:SECTION:OFFSET or swap:REL:FILE:LINE")),
        }
    }

    /// Puts the difference into the tree at `root` (B's).
    ///
    /// # Errors
    ///
    /// The file is not there, is not a snapshot with that section, or has no such lines.
    pub fn apply(&self, root: &Path) -> Result<(), Error> {
        match self {
            Plant::Snap {
                rel,
                file,
                section,
                offset,
            } => {
                let p = root.join(rel).join(file);
                let mut bytes = std::fs::read(&p).map_err(|e| Error::io("read", &p, &e))?;
                let at = {
                    let f = ngfxe_emu_state::d4sn::File::parse(&bytes, &p.display().to_string())
                        .map_err(|e| Error::Format(e.why))?;
                    let sec = f
                        .section(section)
                        .ok_or_else(|| Error::Usage(format!("{} has no section {section}", p.display())))?;
                    if *offset >= sec.length {
                        return Err(Error::Usage(format!(
                            "{section} has {} bytes, no byte {offset}",
                            sec.length
                        )));
                    }
                    usize::try_from(sec.start + offset).unwrap_or(usize::MAX)
                };
                if let Some(b) = bytes.get_mut(at) {
                    *b ^= 0x01;
                }
                std::fs::write(&p, bytes).map_err(|e| Error::io("write", &p, &e))
            }
            Plant::Swap { rel, file, line } => {
                let p = root.join(rel).join(file);
                let bytes = std::fs::read(&p).map_err(|e| Error::io("read", &p, &e))?;
                let mut lines: Vec<&[u8]> = bytes.split_inclusive(|&c| c == b'\n').collect();
                if *line >= lines.len() {
                    return Err(Error::Usage(format!(
                        "{} has {} lines: no lines {line} and {}",
                        p.display(),
                        lines.len(),
                        line + 1
                    )));
                }
                lines.swap(line - 1, *line);
                std::fs::write(&p, lines.concat()).map_err(|e| Error::io("write", &p, &e))
            }
        }
    }
}
