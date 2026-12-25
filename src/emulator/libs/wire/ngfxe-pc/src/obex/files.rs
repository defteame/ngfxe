// SPDX-License-Identifier: MPL-2.0

//! Work on a phone's folders ([`crate::files`]) over OBEX, in one open session, whatever link carries it.
//!
//! A folder is gone to from the service's root, one SETPATH for each part of its path; the 7610 has its drives at the
//! root, `C:` and `E:` \[C\]. OBEX says nothing of their size, and has no request that renames.

use alloc::string::String;
use alloc::vec::Vec;

use super::client::{Carrier, Client, Object, Progress};
use crate::error::Error;
use crate::files::{Drive, FileAnswer, FileStep, Service, split};

/// PC Suite's UUID in the phone's service records \[C: a 7610\].
pub const PC_SUITE: [u8; 16] = [
    0x00, 0x00, 0x50, 0x05, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x02, 0xEE, 0x00, 0x00, 0x01,
];

/// The Target of the CONNECT to `service`; `None` for the Inbox.
#[must_use]
pub fn target(service: &Service) -> Option<&[u8]> {
    match service {
        Service::PcSuite | Service::FileTransfer => Some(&super::FOLDER_BROWSING),
        Service::ObjectPush | Service::MRouter => None,
        Service::Other { target, .. } => Some(target),
    }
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
            FileStep::Write { data, .. } => data.len() as u64,
            _ => 0,
        })
        .sum();
    let mut progress = Progress { before: 0, total };
    let mut out = Vec::new();
    for (k, s) in steps.iter().enumerate() {
        out.push(match step(c, client, service, s, obex_max, progress).await {
            Err(Error::Refused { what, code }) => FileAnswer::Refused {
                what,
                code: u32::from(code),
            },
            r => r?,
        });
        if let FileStep::Write { data, .. } = s {
            progress.before += data.len() as u64;
        }
        c.io().counted(k as u64 + 1, steps.len() as u64);
    }
    Ok(out)
}

/// Whether a phone's file system takes `a` and `b` for one name: it has no upper and lower case.
fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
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
    let offers = service.offers();
    Ok(match s {
        FileStep::Write {
            path, data, modified, ..
        } if !offers.look => {
            let name = split(path).1;
            let o = Object {
                mime: Some(super::guess_type(name)),
                time: modified.as_deref(),
                ..Object::file(name, data)
            };
            client.put(c, &o, obex_max, progress).await?;
            FileAnswer::Done
        }
        FileStep::Rename { .. } => FileAnswer::NotOffered,
        _ if !offers.look => FileAnswer::NotOffered,
        FileStep::Open { .. } if !offers.open => FileAnswer::NotOffered,
        FileStep::Drives => {
            client.root(c).await?;
            let all = client.list(c).await?;
            let drive = |name: String| Drive {
                path: name,
                ..Drive::default()
            };
            FileAnswer::Drives(all.into_iter().filter(|e| e.folder).map(|e| drive(e.name)).collect())
        }
        FileStep::List { path } => {
            client.go(c, path, false).await?;
            FileAnswer::Entries(client.list(c).await?)
        }
        FileStep::Read { path, limit } => {
            let (folder, name) = split(path);
            client.go(c, folder, false).await?;
            match client.get(c, name, *limit).await? {
                Some(b) => FileAnswer::Bytes(b),
                None => FileAnswer::TooLarge,
            }
        }
        FileStep::Write {
            path,
            data,
            make,
            replace,
            modified,
        } => {
            let (folder, name) = split(path);
            client.go(c, folder, *make).await?;
            if !replace && client.list(c).await?.iter().any(|e| same(&e.name, name)) {
                return Ok(FileAnswer::Exists);
            }
            let o = Object {
                time: modified.as_deref(),
                ..Object::file(name, data)
            };
            client.put(c, &o, obex_max, progress).await?;
            FileAnswer::Done
        }
        FileStep::MakeFolder { path } => {
            client.go(c, path, true).await?;
            FileAnswer::Done
        }
        FileStep::Delete { path } | FileStep::RemoveFolder { path } => {
            let (folder, name) = split(path);
            client.go(c, folder, false).await?;
            client.delete(c, name).await?;
            FileAnswer::Done
        }
        FileStep::Open { path } => {
            let (folder, name) = split(path);
            client.go(c, folder, false).await?;
            client.open(c, name).await?;
            FileAnswer::Done
        }
        FileStep::Capability => FileAnswer::Bytes(client.capability(c).await?),
    })
}

#[cfg(test)]
mod tests;
