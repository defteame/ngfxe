// SPDX-License-Identifier: MPL-2.0

//! The private handoff between the factory and the publisher. The last upload is the original manifest for a
//! folder of images judged by the one pair, each of one medium. With an image of a lay of its own (more media among
//! them) it is a self-contained registry index at the same staging key. This lets the server use a fixed set of links
//! before it knows any content hashes. An old publisher refuses that schema. Neither the folder's manifest nor any
//! public manifest gains an entry of a lay of its own.

use std::path::Path;

use ngfxe_images::listing::{self, Reads};
use ngfxe_images::manifest::{MANIFEST_MAX, MANIFEST_NAME, Manifest, PROFILE_EXT};
use ngfxe_registry::Index;

use super::{Folder, Links};
use crate::s3::put_presigned;

/// Reads the handoff in staging, or a local folder with its own registry part. A publisher cannot skip a bad
/// entry or a procedure it does not understand.
///
/// # Errors
/// Missing, incomplete or invalid listing, or an unsupported image.
pub fn staged_with(from: &Folder, reads: Reads<'_>) -> Result<Manifest, String> {
    let bytes = from
        .read(MANIFEST_NAME, MANIFEST_MAX)?
        .ok_or_else(|| format!("{}: no {MANIFEST_NAME}", from.describe()))?;
    read(from, &bytes, reads)
}

fn read(from: &Folder, bytes: &[u8], reads: Reads<'_>) -> Result<Manifest, String> {
    let l = listing::read(bytes, reads).map_err(|e| format!("{}: {e}", from.describe()))?;
    if !l.skipped.is_empty() {
        return Err(format!("{}: {}", from.describe(), l.skipped.join(", ")));
    }
    let mut m = l.manifest;
    if let Some(index) = l.index {
        if !index.parts.is_empty() {
            return Err("staging needs a self-contained index".to_owned());
        }
    } else if let Folder::Dir(dir) = from {
        if let Some(raw) = from.read(ngfxe_registry::INDEX_NAME, MANIFEST_MAX)? {
            let local = Index::read(&raw).map_err(|e| e.to_string())?;
            if !local.skipped.is_empty() {
                return Err(format!("{}: invalid registry entries", from.describe()));
            }
        }
        let (entries, notes) = crate::publish::media_in(dir);
        if !notes.is_empty() {
            return Err(format!("{}: {}", from.describe(), notes.join(", ")));
        }
        for e in entries {
            let img = listing::flash_image(&e, reads)?;
            if !img.of_own_lay() {
                return Err(format!("{}: no lay of its own in the media part", img.id));
            }
            m.images.push(img);
        }
    }
    m.check().map_err(|e| e.to_string())?;
    Ok(m)
}

/// The staging document and file names, in upload order. The public part's own name includes its hash, so that
/// part cannot itself have a link prepared before the factory runs.
pub(crate) fn plan(dir: &Path, reads: Reads<'_>) -> Result<(Vec<u8>, Vec<String>), String> {
    let from = Folder::Dir(dir.to_owned());
    let mut body = from
        .read(MANIFEST_NAME, MANIFEST_MAX)?
        .ok_or_else(|| format!("no {MANIFEST_NAME}"))?;
    let mut m = read(&from, &body, reads)?;
    let mut names = Vec::new();
    for img in &m.images {
        names.push(img.file.url.clone());
        names.extend(img.media.iter().map(|x| x.file.url.clone()));
        names.extend(img.stamp.as_ref().map(|s| s.url.clone()));
        names.extend(img.profile.as_ref().map(|p| p.file.url.clone()));
    }
    if m.images.iter().any(ngfxe_images::manifest::Image::of_own_lay) {
        m.images.sort_by(|a, b| a.id.cmp(&b.id));
        let mut index = Index::new("Staged images", &m.made, 1);
        index.producer = Some(m.producer.clone());
        index.entries = m.images.iter().map(|i| listing::entry_of(i, &m.made)).collect();
        body = index.to_json().into_bytes();
        if body.len() as u64 > MANIFEST_MAX || read(&from, &body, reads)? != m {
            return Err("the staged index does not reproduce the folder".to_owned());
        }
    }
    names.push(MANIFEST_NAME.to_owned());
    Ok((body, names))
}

/// Sends the complete set of members, stamps and profiles, then their listing. Require exactly their PUT links before
/// sending the first file; a profile's link alone may be left over, since the links are made before the factory runs and
/// an image may come without one.
///
/// # Errors
/// A file or link missing or unexpected, an invalid folder, or a failed transfer.
pub fn upload_with(dir: &Path, links: &Links, reads: Reads<'_>) -> Result<Vec<(String, u64)>, String> {
    if links.method != "PUT" {
        return Err(format!("the links are for {}, not PUT", links.method));
    }
    let (listing, names) = plan(dir, reads)?;
    if let Some(n) = names.iter().find(|n| !links.links.contains_key(*n)) {
        return Err(format!("no link for {n}, which the folder names"));
    }
    let over: Vec<&String> = links.links.keys().filter(|n| !names.contains(n)).collect();
    if let Some(n) = over.iter().find(|n| !n.ends_with(PROFILE_EXT)) {
        return Err(format!("a link for {n}, which the folder does not name"));
    }
    if names.len() + over.len() != links.links.len() {
        return Err("a file name occurs more than once in the folder's listing".to_owned());
    }
    let mut sent = Vec::new();
    for n in names {
        let ty = if n.ends_with(".gz") {
            "application/gzip"
        } else if n.ends_with(".json") {
            "application/json"
        } else {
            return Err(format!("{n}: not a member, a stamp or a manifest"));
        };
        let bytes;
        let body = if n == MANIFEST_NAME {
            &listing
        } else {
            bytes = std::fs::read(dir.join(&n)).map_err(|e| format!("{n}: {e}"))?;
            &bytes
        };
        let url = links.links.get(&n).ok_or_else(|| format!("no link for {n}"))?;
        put_presigned(url, body, ty).map_err(|e| format!("{n}: {e}"))?;
        sent.push((n, body.len() as u64));
    }
    Ok(sent)
}
