// SPDX-License-Identifier: MPL-2.0

//! A message's files on the command line's side: the file a flag names, read before anything runs (`--mms-in`'s
//! picture, `--mail-in`'s and `--sync-in`'s files), and the parts of a message the phone sent, saved in a folder of its
//! own (`--mms-out`, `--mail-out`).

use std::path::Path;

use ngfxe_app_model::mms;
use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_host::files::{self, ReadError};

/// The file at `path` for `flag`, `max` octets at most: its name and its octets, or why not. One larger than a message
/// takes is refused by its name before anything runs.
pub(super) fn read(flag: &str, path: &str, max: usize) -> Result<(String, Vec<u8>), String> {
    let data = files::read(path, Some(max as u64)).map_err(|e| match e {
        ReadError::Unread(n) => format!("{flag} {path}: {n} bytes, more than the {max} a message takes"),
        ReadError::Missing | ReadError::CannotOpen => format!("{flag} {path}: cannot open"),
    })?;
    let name = Path::new(path)
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    Ok((name, data))
}

/// The parts of message `id` the phone sent, saved as `dir/<id>/<part>`: the line that says so, or why not. `what`
/// begins it (`mms: message`).
pub(super) fn save(dir: &str, what: &str, id: u32, parts: &[MmsPart]) -> String {
    let folder = Path::new(dir).join(id.to_string());
    if std::fs::create_dir_all(&folder).is_err() {
        return format!("ngfxe run: {what} {id}: cannot create {}", folder.display());
    }
    // a name of the phone's own, kept to its last path segment; a part without one numbered
    let names = mms::part_names(parts);
    for (p, name) in parts.iter().zip(&names) {
        let path = folder.join(name);
        if files::write(&path.to_string_lossy(), &p.data).is_err() {
            return format!("ngfxe run: {what} {id}: cannot write {}", path.display());
        }
    }
    format!(
        "ngfxe run: {what} {id} the phone sent saved in {} ({})",
        folder.display(),
        names.join(", ")
    )
}
