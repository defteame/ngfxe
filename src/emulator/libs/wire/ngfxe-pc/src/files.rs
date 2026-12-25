// SPDX-License-Identifier: MPL-2.0

//! Work on the files of a running phone, one set of words for every link and every service that gives them: what a
//! person does in a file window (look, copy to the PC, copy to the phone, rename, delete) and what an installation does.
//!
//! A job does a list of [`FileStep`]s in one session and brings a [`FileAnswer`] for each. What a service can do is
//! known before one starts ([`Service::offers`]); how it does it is the service's own module ([`crate::obex::files`],
//! [`crate::mrouter::files`]).
//!
//! **A path** is written as the phone writes it: `E:\Images\a.jpg`, `/` as good as `\`. The empty one is where the
//! drives are.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use serde::Serialize;

/// A service of the phone's that gives its files, or takes some.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum Service {
    /// PC Suite's over OBEX: the phone's drives with their folders. The 7610 has it; the 6600 does not \[C:fw\].
    PcSuite,
    /// The Bluetooth profile File Transfer. The real 7610 shows nothing there \[C\].
    FileTransfer,
    /// Object Push: the phone's Inbox, which takes files and shows none.
    ObjectPush,
    /// The 6600's way to the maker's PC software: its file service behind mRouter ([`crate::mrouter::files`]).
    MRouter,
    /// Another one that speaks OBEX, by its UUID in the phone's service records and its Target.
    Other {
        /// Its UUID.
        uuid: [u8; 16],
        /// The CONNECT's Target.
        target: Vec<u8>,
    },
}

impl Service {
    /// Its name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Service::PcSuite => "PC Suite",
            Service::FileTransfer => "File Transfer",
            Service::ObjectPush => "Object Push",
            Service::MRouter => "mRouter",
            Service::Other { .. } => "another service",
        }
    }

    /// What it can do.
    #[must_use]
    pub const fn offers(&self) -> Offers {
        let folders = Offers {
            look: true,
            write: true,
            delete: true,
            rename: false,
            open: false,
        };
        match self {
            Service::PcSuite => Offers { open: true, ..folders },
            Service::FileTransfer | Service::Other { .. } => folders,
            Service::ObjectPush => Offers {
                look: false,
                delete: false,
                ..folders
            },
            Service::MRouter => Offers {
                rename: true,
                ..folders
            },
        }
    }
}

/// What a service can do, as far as is known before it is used.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[allow(clippy::struct_excessive_bools, reason = "a set, each member by its name")]
pub struct Offers {
    /// Its drives and folders are shown, and files read.
    pub look: bool,
    /// It takes files, and makes folders where it shows them.
    pub write: bool,
    /// It deletes files and folders.
    pub delete: bool,
    /// It renames.
    pub rename: bool,
    /// The phone opens a file when asked.
    pub open: bool,
}

/// Something in a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// It is a folder.
    pub folder: bool,
    /// Its size in bytes.
    pub size: Option<u64>,
    /// When it was last changed, as the phone writes it (`20040921T120000Z`).
    pub modified: Option<String>,
    /// What may be done with it: `R` read, `W` written, `D` deleted.
    pub permissions: Option<String>,
}

/// A drive of the phone's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub struct Drive {
    /// Its letter, as a path begins with it: `E:`.
    pub path: String,
    /// Its name, when it has one and the service says it.
    pub name: Option<String>,
    /// Its size in bytes.
    pub size: Option<u64>,
    /// The bytes free on it.
    pub free: Option<u64>,
    /// Whether it can be written.
    pub writable: Option<bool>,
}

/// One thing to do.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileStep {
    /// The phone's drives.
    Drives,
    /// What is in the folder `path`.
    List {
        /// The folder.
        path: String,
    },
    /// A file's bytes. The phone may keep a file it has just taken open until the session ends: one written in this
    /// session is read in the next.
    Read {
        /// The file.
        path: String,
        /// The most bytes to fetch.
        limit: usize,
    },
    /// A file for the phone. To the Inbox ([`Service::ObjectPush`]) its path is its name alone, and nothing is replaced.
    Write {
        /// The file.
        path: String,
        /// Its bytes.
        data: Vec<u8>,
        /// Its folder is made where it is missing.
        make: bool,
        /// A file of that name is replaced; else it stays, and the answer is [`FileAnswer::Exists`].
        replace: bool,
        /// When it was last changed, in the words of [`Entry::modified`]; `None`: the phone is told no date.
        modified: Option<String>,
    },
    /// Another name in the same folder.
    Rename {
        /// The file or folder.
        path: String,
        /// Its new name.
        name: String,
    },
    /// A folder, and those it is in where they are missing.
    MakeFolder {
        /// The folder.
        path: String,
    },
    /// A file deleted.
    Delete {
        /// The file.
        path: String,
    },
    /// A folder deleted. With one that is not empty a phone may refuse, as the 6600 does behind mRouter \[C:run\], or
    /// delete all that is in it.
    RemoveFolder {
        /// The folder.
        path: String,
    },
    /// The phone opens the file as its own file list does: an archive (`.sis`, `.jar`) starts its installation.
    Open {
        /// The file.
        path: String,
    },
    /// The phone's description of itself (OBEX's capability object, XML).
    Capability,
}

/// What became of a step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum FileAnswer {
    /// The drives.
    Drives(Vec<Drive>),
    /// What is in the folder.
    Entries(Vec<Entry>),
    /// The file's bytes, or the capability object's.
    Bytes(Vec<u8>),
    /// The file is larger than the step's limit, and was left there.
    TooLarge,
    /// Done.
    Done,
    /// There is a file of that name already, untouched.
    Exists,
    /// The phone has the file open.
    InUse,
    /// The service cannot do this.
    NotOffered,
    /// The phone refused.
    Refused {
        /// What was asked.
        what: String,
        /// Its code, of the service's own kind (OBEX: [`crate::obex::response_words`]).
        code: u32,
    },
}

impl fmt::Display for FileAnswer {
    /// In a line, a file's bytes by their number alone.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileAnswer::Drives(d) => {
                f.write_str("drives")?;
                d.iter().try_for_each(|d| write!(f, " {}", d.path))
            }
            FileAnswer::Entries(e) => {
                write!(f, "{} entries", e.len())?;
                e.iter()
                    .try_for_each(|e| write!(f, ", {}{}", e.name, if e.folder { "/" } else { "" }))
            }
            FileAnswer::Bytes(b) => write!(f, "{} bytes", b.len()),
            FileAnswer::TooLarge => f.write_str("too large"),
            FileAnswer::Done => f.write_str("done"),
            FileAnswer::Exists => f.write_str("there is one of that name already"),
            FileAnswer::InUse => f.write_str("in use on the phone"),
            FileAnswer::NotOffered => f.write_str("the service cannot do this"),
            FileAnswer::Refused { what, code } => write!(f, "{what}: refused with {code:#x}"),
        }
    }
}

/// `path` as its folder and the name in it.
#[must_use]
pub fn split(path: &str) -> (&str, &str) {
    let path = path.trim_end_matches(['/', '\\']);
    path.rfind(['/', '\\'])
        .map_or(("", path), |at| (&path[..at], &path[at + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_a_folder_and_a_name() {
        assert_eq!(split("E:\\Images\\a.jpg"), ("E:\\Images", "a.jpg"));
        assert_eq!(split("E:/Images/"), ("E:", "Images"));
        assert_eq!(split("a.vcf"), ("", "a.vcf"));
        assert_eq!(split("E:"), ("", "E:"));
        assert_eq!(split(""), ("", ""));
    }

    #[test]
    fn the_inbox_shows_nothing() {
        let inbox = Service::ObjectPush.offers();
        assert!(inbox.write && !inbox.look && !inbox.delete && !inbox.open);
        assert!(Service::PcSuite.offers().open && !Service::PcSuite.offers().rename);
    }
}
