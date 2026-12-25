// SPDX-License-Identifier: MPL-2.0

//! Work on a phone's folders over OBEX, step by step in one session, whatever link carries it: what a person does in a
//! file window (look, copy to the PC, copy to the phone, delete) and what an installation does.
//!
//! A folder is named from the service's root, its parts between `/` or `\`: `E:/Images`. The root itself is the empty
//! name; the 7610 has its drives there, `C:` and `E:` \[C\].

use alloc::string::String;
use alloc::vec::Vec;

use serde::Serialize;

use super::client::{Carrier, Client, Object, Progress};
use super::listing::Entry;
use crate::error::Error;

/// A service of the phone's that takes OBEX.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
pub enum Service {
    /// PC Suite's: the phone's drives with their folders. The 7610 has it; the 6600 does not \[C:fw\].
    PcSuite,
    /// The Bluetooth profile File Transfer. The real 7610 shows nothing there \[C\].
    FileTransfer,
    /// Object Push: the phone's Inbox, which takes files and shows none.
    ObjectPush,
    /// Another one, by its UUID in the phone's service records and its Target.
    Other {
        /// Its UUID.
        uuid: [u8; 16],
        /// The CONNECT's Target.
        target: Vec<u8>,
    },
}

impl Service {
    /// PC Suite's UUID in the phone's service records \[C: a 7610\].
    pub const PC_SUITE: [u8; 16] = [
        0x00, 0x00, 0x50, 0x05, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x02, 0xEE, 0x00, 0x00, 0x01,
    ];

    /// The CONNECT's Target; `None` for the Inbox.
    #[must_use]
    pub fn target(&self) -> Option<&[u8]> {
        match self {
            Service::PcSuite | Service::FileTransfer => Some(&super::FOLDER_BROWSING),
            Service::ObjectPush => None,
            Service::Other { target, .. } => Some(target),
        }
    }

    /// Its name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Service::PcSuite => "PC Suite",
            Service::FileTransfer => "File Transfer",
            Service::ObjectPush => "Object Push",
            Service::Other { .. } => "another service",
        }
    }
}

/// One thing to do.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileStep {
    /// What is in `folder`.
    List {
        /// The folder.
        folder: String,
    },
    /// A file's bytes. The phone may keep a file it has just taken open until the session ends: one put in this session
    /// is read in the next.
    Get {
        /// Its folder.
        folder: String,
        /// Its name.
        name: String,
        /// The most bytes to fetch.
        limit: usize,
    },
    /// A file into a folder. To the Inbox ([`Service::ObjectPush`]) there is no folder, and nothing is replaced.
    Put {
        /// The folder.
        folder: String,
        /// The file's name.
        name: String,
        /// Its bytes.
        data: Vec<u8>,
        /// The folder is made where it is missing.
        make: bool,
        /// A file of that name is replaced; else it stays, and the answer is [`FileAnswer::Exists`].
        replace: bool,
    },
    /// A file, or a folder, deleted. What a phone does with a folder that is not empty is not known yet: it may refuse,
    /// or delete all that is in it.
    Delete {
        /// Its folder.
        folder: String,
        /// Its name.
        name: String,
    },
    /// The phone's capability object.
    Capability,
    /// The phone opens the file as its own file list does ([`Client::open`]).
    Open {
        /// Its folder.
        folder: String,
        /// Its name.
        name: String,
    },
}

/// What became of a step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum FileAnswer {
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
    /// The phone refused: its response code ([`super::response_words`]).
    Refused {
        /// What was asked.
        what: String,
        /// The code.
        code: u8,
    },
}

/// Runs `steps` one after the other in the open session `client`, packets of at most `obex_max` bytes. Returns an
/// answer for each; a refusal is one, and the steps behind it are still done.
///
/// # Errors
///
/// The carrier's: the session is over, and so are the steps behind.
pub async fn run<C: Carrier>(
    c: &mut C,
    client: &Client,
    service: &Service,
    steps: &[FileStep],
    obex_max: usize,
) -> Result<Vec<FileAnswer>, Error> {
    let total: u64 = steps
        .iter()
        .map(|s| match s {
            FileStep::Put { data, .. } => data.len() as u64,
            _ => 0,
        })
        .sum();
    let mut progress = Progress { before: 0, total };
    let mut out = Vec::new();
    for (k, s) in steps.iter().enumerate() {
        out.push(match step(c, client, service, s, obex_max, progress).await {
            Err(Error::Refused { what, code }) => FileAnswer::Refused { what, code },
            r => r?,
        });
        if let FileStep::Put { data, .. } = s {
            progress.before += data.len() as u64;
        }
        c.io().counted(k as u64 + 1, steps.len() as u64);
    }
    Ok(out)
}

/// One step.
async fn step<C: Carrier>(
    c: &mut C,
    client: &Client,
    service: &Service,
    s: &FileStep,
    obex_max: usize,
    progress: Progress,
) -> Result<FileAnswer, Error> {
    Ok(match s {
        FileStep::List { folder } => {
            client.go(c, folder, false).await?;
            FileAnswer::Entries(client.list(c).await?)
        }
        FileStep::Get { folder, name, limit } => {
            client.go(c, folder, false).await?;
            match client.get(c, name, *limit).await? {
                Some(b) => FileAnswer::Bytes(b),
                None => FileAnswer::TooLarge,
            }
        }
        FileStep::Put { name, data, .. } if *service == Service::ObjectPush => {
            let o = Object {
                mime: Some(super::guess_type(name)),
                ..Object::file(name, data)
            };
            client.put(c, &o, obex_max, progress).await?;
            FileAnswer::Done
        }
        FileStep::Put {
            folder,
            name,
            data,
            make,
            replace,
        } => {
            client.go(c, folder, *make).await?;
            // the phones' file systems know one name whatever its case
            if !replace
                && client
                    .list(c)
                    .await?
                    .iter()
                    .any(|e| e.name.to_lowercase() == name.to_lowercase())
            {
                return Ok(FileAnswer::Exists);
            }
            client.put(c, &Object::file(name, data), obex_max, progress).await?;
            FileAnswer::Done
        }
        FileStep::Delete { folder, name } => {
            client.go(c, folder, false).await?;
            client.delete(c, name).await?;
            FileAnswer::Done
        }
        FileStep::Capability => FileAnswer::Bytes(client.capability(c).await?),
        FileStep::Open { folder, name } => {
            client.go(c, folder, false).await?;
            client.open(c, name).await?;
            FileAnswer::Done
        }
    })
}

#[cfg(test)]
mod tests;
