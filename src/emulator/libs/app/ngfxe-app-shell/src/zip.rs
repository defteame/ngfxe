// SPDX-License-Identifier: MPL-2.0

//! A zip archive of stored files (PKWARE's APPNOTE 6.3.10, §4.3–§4.4: local headers, the central directory, the end
//! record; method 0, no compression: a die is 16 MiB of mostly erased flash, but the export is a copy the person keeps
//! and must open everywhere). What *Export phone instance* downloads on the web: the phone's folder, file by file,
//! under its folder's name. No ZIP64: a phone folder is far below 4 GiB, and [`Zip::add`] refuses a file or an archive
//! that would pass it. Written and read by `ngfxe-zip`, with the export's options and the import's rules.
//!
//! Read back by an import ([`read`], [`instance`]): an exported instance's zip taken in whole (its one phone folder,
//! found as an import finds one), stored or deflated members (what an operating system makes of a folder zipped again),
//! each checked against its CRC-32, no member path leaving the archive's folder; an archive of no instance, or of
//! several, is refused.

use ngfxe_app_model::folder::{MEDIA_DIR, NOR_FILE};
use ngfxe_zip::{DosTime, Error, Form, Limits, Names, Rules, StreamWriter, Writer};

/// An archive being written.
pub struct Zip(Writer);

impl Default for Zip {
    fn default() -> Zip {
        // every file stored, the names UTF-8
        Zip(Writer::new(true))
    }
}

/// The MS-DOS date and time of a count of seconds since 1970, UTC (APPNOTE §4.4.6: 2-second resolution, from 1980).
#[must_use]
pub fn dos_time(unix: u64) -> DosTime {
    let (y, mo, d, h, mi, s) = ngfxe_app_model::folder::civil(unix);
    if y < 1980 {
        return DosTime::EARLIEST;
    }
    let time = (h << 11) | (mi << 5) | (s / 2);
    let date = ((y - 1980) << 9) | (mo << 5) | d;
    DosTime {
        time: u16::try_from(time).unwrap_or(0),
        date: u16::try_from(date).unwrap_or(0),
    }
}

impl Zip {
    /// An empty archive.
    #[must_use]
    pub fn new() -> Zip {
        Zip::default()
    }

    /// Adds a file: its path in the archive (`/`-separated, UTF-8) and its bytes, stamped `unix`.
    ///
    /// # Errors
    /// A file or an archive past 4 GiB, or more than 65,535 files (no ZIP64 here).
    pub fn add(&mut self, name: &str, bytes: &[u8], unix: u64) -> Result<(), String> {
        self.0.add(name, bytes, dos_time(unix)).map_err(|e| e.to_string())
    }

    /// The archive's bytes.
    ///
    /// # Errors
    /// An archive past 4 GiB.
    pub fn finish(self) -> Result<Vec<u8>, String> {
        self.0.finish().map_err(|e| e.to_string())
    }
}

/// An archive given out piece by piece as it is made ([`Zip`]'s, byte for byte): the host writes each piece, or hands it
/// on, before it asks for the next, so it never holds more than a file.
pub struct Stream(StreamWriter);

impl Default for Stream {
    fn default() -> Stream {
        Stream(StreamWriter::new(true))
    }
}

impl Stream {
    /// An empty archive.
    #[must_use]
    pub fn new() -> Stream {
        Stream::default()
    }

    /// The header of a file, as [`Zip::add`] adds one: the caller gives it out, then `bytes`.
    ///
    /// # Errors
    /// As [`Zip::add`]'s.
    pub fn file(&mut self, name: &str, bytes: &[u8], unix: u64) -> Result<Vec<u8>, String> {
        self.0.file(name, bytes, dos_time(unix)).map_err(|e| e.to_string())
    }

    /// The archive's last bytes.
    ///
    /// # Errors
    /// An archive past 4 GiB.
    pub fn finish(self) -> Result<Vec<u8>, String> {
        self.0.finish().map_err(|e| e.to_string())
    }
}

/// The most an archive's files may hold in all when read back (an exported instance: its memory, snapshots and logs,
/// far below this).
pub const READ_MAX: u64 = 2 << 30;

/// How an import reads: [`READ_MAX`] in all, each member's path through [`member_path`], an operating system's zip
/// taken as it is.
const READ: Rules = Rules {
    limits: Limits::total(READ_MAX),
    names: Names::Lossy(member_path),
    form: Form::Loose,
};

/// A member's path as an import takes it: `/`-separated (a backslash read as one), never leaving the archive's folder
/// (no `..`, nothing absolute, no drive); else `None`.
fn member_path(raw: &str) -> Option<String> {
    let p = raw.replace('\\', "/");
    if p.starts_with('/') || p.contains(':') || p.chars().any(char::is_control) {
        return None;
    }
    let parts: Vec<&str> = p.split('/').filter(|x| !x.is_empty() && *x != ".").collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    Some(parts.join("/"))
}

/// The members of an archive, stored (method 0) or deflated (method 8), each checked against its CRC-32: each file's
/// path (`/`-separated) and bytes in archive order, folders left out. What [`Zip`] writes, and what an operating
/// system's "compress to a zip" makes of a folder.
///
/// # Errors
/// What makes it unreadable: no end record, a broken directory, an encrypted or ZIP64 member, another method, a damaged
/// member, a path that leaves the archive's folder, more than [`READ_MAX`] in all.
pub fn read(zip: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    ngfxe_zip::members(zip, &READ).map_err(|e| match e {
        Error::BadName(raw) => format!("{raw}: a path that leaves the archive's folder"),
        Error::Total(_) => format!("its files hold more than {} GiB", READ_MAX >> 30),
        e => e.to_string(),
    })
}

/// An exported instance read back from its zip: its folder's name, its files (each by its path in the folder), and
/// how many other members were left out.
#[derive(Debug, PartialEq, Eq)]
pub struct Instance {
    /// The folder's name.
    pub folder: String,
    /// Its files: each one's path in the folder, and its bytes.
    pub files: Vec<(String, Vec<u8>)>,
    /// The archive's other members, left out.
    pub left: usize,
}

/// The instance an archive holds (*Export phone instance*'s zip: the phone's folder, file by file, under its name),
/// found as an import finds a phone folder (`layout::classify`: the folder of a `media/upp.nor`).
///
/// # Errors
/// An archive that does not read ([`read`]'s words), one that holds no instance, or one that holds more than one.
pub fn instance(zip: &[u8]) -> Result<Instance, String> {
    let members = read(zip)?;
    // the phone folders: each the folder of a media/upp.nor (the archive's own top, without a folder, is none)
    let medium = format!("/{MEDIA_DIR}/{NOR_FILE}");
    let roots: Vec<&str> = members
        .iter()
        .filter_map(|(n, _)| n.strip_suffix(medium.as_str()))
        .collect();
    let root = match roots.as_slice() {
        [] => {
            return Err(format!(
                "no phone instance in it: an exported phone instance's zip holds its folder, with the phone's \
                 memory ({MEDIA_DIR}/{NOR_FILE})"
            ));
        }
        [one] => (*one).to_owned(),
        more => {
            let names: Vec<&str> = more.iter().map(|r| r.rsplit('/').next().unwrap_or(r)).collect();
            return Err(format!(
                "{} phone instances in one zip ({}): an import takes one phone instance's zip at a time",
                more.len(),
                names.join(", ")
            ));
        }
    };
    let folder = root.rsplit('/').next().unwrap_or(&root).to_owned();
    let prefix = format!("{root}/");
    let mut files = Vec::new();
    let mut left = 0;
    for (name, bytes) in members {
        match name.strip_prefix(&prefix) {
            Some(rel) => files.push((rel.to_owned(), bytes)),
            None => left += 1,
        }
    }
    Ok(Instance { folder, files, left })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_is_well_formed() {
        let mut z = Zip::new();
        z.add("p/media/upp.nor", &[0xFF; 100], 1_790_000_000).unwrap();
        z.add("p/rtc.txt", b"seconds=5\n", 1_790_000_000).unwrap();
        let b = z.finish().unwrap();
        assert_eq!(&b[..4], b"PK\x03\x04");
        let end = b.len() - 22;
        assert_eq!(&b[end..end + 4], b"PK\x05\x06");
        assert_eq!(u16::from_le_bytes([b[end + 10], b[end + 11]]), 2, "two entries");
        let dir = u32::from_le_bytes([b[end + 16], b[end + 17], b[end + 18], b[end + 19]]) as usize;
        assert_eq!(&b[dir..dir + 4], b"PK\x01\x02");
        // the first entry's CRC is the data's
        assert_eq!(
            u32::from_le_bytes([b[14], b[15], b[16], b[17]]),
            ngfxe_digest::crc32(&[0xFF; 100])
        );
        assert_eq!(
            dos_time(1_790_000_000),
            DosTime {
                time: (14 << 11) | (13 << 5) | 10,
                date: (46 << 9) | (9 << 5) | 21
            }
        );
        assert_eq!(dos_time(0), DosTime::EARLIEST, "before 1980: its first day");
    }

    /// The phone folder's medium, as its folder names it (`media/…`).
    fn medium() -> String {
        format!("{MEDIA_DIR}/{NOR_FILE}")
    }

    /// An exported instance's archive: `folder`'s files under its name.
    fn exported(folder: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = Zip::new();
        for (rel, b) in files {
            z.add(&format!("{folder}/{rel}"), b, 1_790_000_000).unwrap();
        }
        z.finish().unwrap()
    }

    #[test]
    fn an_exported_instance_reads_back_whole() {
        let m = medium();
        let zip = exported(
            "desk-phone",
            &[
                (m.as_str(), &[0xFF; 64]),
                (
                    "rtc.txt",
                    b"seconds=5
",
                ),
            ],
        );
        let i = instance(&zip).unwrap();
        assert_eq!(i.folder, "desk-phone");
        assert_eq!(
            i.files,
            vec![
                (m.clone(), vec![0xFF; 64]),
                (
                    "rtc.txt".to_owned(),
                    b"seconds=5
"
                    .to_vec()
                )
            ]
        );
        assert_eq!(i.left, 0);
    }

    #[test]
    fn a_folder_zipped_again_reads_too_deflated_and_under_a_folder_of_its_own() {
        // what an operating system's "compress" makes of the unzipped folder: deflated members, the folder entries
        // listed, the folder inside another
        let memory = vec![0xFF; 4096];
        let zip = ngfxe_zip::write(
            &[
                (format!("exports/desk-phone/{}", medium()).as_str(), &memory),
                (
                    "exports/desk-phone/rtc.txt",
                    b"seconds=5
",
                ),
                ("exports/notes.txt", b"mine"),
            ],
            ngfxe_zip::Options {
                method: ngfxe_zip::Method::DeflateIfSmaller,
                utf8: true,
            },
            DosTime::EARLIEST,
        )
        .unwrap();
        let i = instance(&zip).unwrap();
        assert_eq!(i.folder, "desk-phone");
        assert_eq!(i.files[0], (medium(), memory));
        assert_eq!(i.left, 1, "the other file left out");
    }

    #[test]
    fn a_zip_of_no_instance_or_of_several_is_refused_in_words() {
        let none = exported("pictures", &[("a.png", b"png")]);
        assert!(instance(&none).unwrap_err().starts_with("no phone instance in it"));
        let mut z = Zip::new();
        z.add(&format!("one/{}", medium()), &[1], 0).unwrap();
        z.add(&format!("two/{}", medium()), &[2], 0).unwrap();
        let two = z.finish().unwrap();
        assert_eq!(
            instance(&two).unwrap_err(),
            "2 phone instances in one zip (one, two): an import takes one phone instance's zip at a time"
        );
        assert!(
            instance(b"not a zip at all")
                .unwrap_err()
                .starts_with("not a readable zip archive")
        );
    }

    #[test]
    fn a_member_that_leaves_its_folder_or_does_not_match_its_record_is_refused() {
        let mut z = Zip::new();
        z.add(&format!("../p/{}", medium()), &[1], 0).unwrap();
        assert!(
            read(&z.finish().unwrap())
                .unwrap_err()
                .contains("leaves the archive's folder")
        );
        let mut z = Zip::new();
        z.add(&format!("C:/p/{}", medium()), &[1], 0).unwrap();
        assert!(
            read(&z.finish().unwrap())
                .unwrap_err()
                .contains("leaves the archive's folder")
        );
        // a byte of a stored member changed: its CRC-32 no more the record's
        let m = medium();
        let mut zip = exported("p", &[(m.as_str(), &[7; 16])]);
        let at = zip.windows(16).position(|w| w == [7; 16]).unwrap();
        zip[at] = 8;
        assert!(read(&zip).unwrap_err().contains("is damaged"));
    }
}
