// SPDX-License-Identifier: MPL-2.0

//! The built-in sounds from this computer's files: what a native frontend (the command line, the desktop app's core)
//! answers the session's `SoundRequest` with. The folder is the first of: the one named (`--sounds DIR`), `sounds/`
//! beside the program (the desktop app's installation and portable zip), the repository's
//! `modules/ngfxe-assets/sounds/` (a program built from the tree); one that holds no `sounds.json` is passed over.
//!
//! An answer comes from the set: the file the SHA-256 names (`ngfxe_sounds::find`), read and held to its own SHA-256,
//! then decoded by the decoder every host uses (`ngfxe_sounds::opus`, ropus's fixed point), or its frames as stored.
//! The session checks the samples' digest again before the machine hears them.
//!
//! The folder's two names ([`MANIFEST`], [`BESIDE`]) are always here: xtask places a binary's sounds beside it by them.
//! Finding the folder and answering (`Sounds`, `Data`) need the `sounds` feature, which brings the set and its decoder
//! (`ngfxe-sounds` with `decode`). The command line and the desktop app's core turn it on, so a program that answers no
//! sound (the firmware tools, the gateway, xtask) links no Opus decoder.

#[cfg(feature = "sounds")]
use std::path::{Path, PathBuf};

#[cfg(feature = "sounds")]
use ngfxe_sounds::Want;

/// The manifest a sounds folder holds.
pub const MANIFEST: &str = "sounds.json";
/// The folder beside a program.
pub const BESIDE: &str = "sounds";

/// A built-in sound's content, as the session takes it.
#[cfg(feature = "sounds")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    /// A decoding's samples, interleaved.
    Pcm(Vec<i16>),
    /// An item's far end's frames, as stored.
    Frames(Vec<u8>),
}

/// The sounds folder found, and the answers made (kept for a request asked again: a replay, a load).
#[cfg(feature = "sounds")]
#[derive(Debug)]
pub struct Sounds {
    dir: PathBuf,
    made: Vec<([u8; 32], Data)>,
}

/// Whether `dir` holds a sounds folder.
#[cfg(feature = "sounds")]
fn holds(dir: &Path) -> bool {
    dir.join(MANIFEST).is_file()
}

#[cfg(feature = "sounds")]
impl Sounds {
    /// The folder: `explicit`, else beside the program, else the repository's; `None` when none holds a manifest.
    #[must_use]
    pub fn find(explicit: Option<&Path>) -> Option<Sounds> {
        let beside = std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.join(BESIDE)));
        // a program built for others has no tree to look in (`roots::repository`)
        let tree = crate::roots::repository().map(|r| r.join("modules").join("ngfxe-assets").join("sounds"));
        let dir = match explicit {
            Some(d) => holds(d).then(|| d.to_path_buf()),
            None => beside.filter(|d| holds(d)).or_else(|| tree.filter(|t| holds(t))),
        }?;
        Some(Sounds { dir, made: Vec::new() })
    }

    /// The folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The answer to the machine's want `sha256`: its file read and checked, a decoding decoded.
    ///
    /// # Errors
    /// A SHA-256 the set does not name, a file that is not there or not the set's, a decoding the decoder refused.
    pub fn answer(&mut self, sha256: &[u8; 32]) -> Result<Data, String> {
        if let Some((_, d)) = self.made.iter().find(|(s, _)| s == sha256) {
            return Ok(d.clone());
        }
        let want = ngfxe_sounds::find(sha256)
            .ok_or_else(|| format!("{}: not a sound of this build's set", ngfxe_digest::Hex(sha256)))?;
        let (file, bytes, file_sha) = want.file();
        let path = self.dir.join(file);
        let b = std::fs::read(&path).map_err(|_| format!("cannot read {}", path.display()))?;
        if b.len() as u64 != u64::from(bytes) || ngfxe_digest::sha256(&b) != file_sha {
            return Err(format!(
                "{} is not the set's file (its length or its SHA-256)",
                path.display()
            ));
        }
        let d = match want {
            Want::Pcm { form, .. } => Data::Pcm(
                ngfxe_sounds::opus::decode(&b, form.rate, form.channels)
                    .map_err(|e| format!("{}: {e}", path.display()))?,
            ),
            Want::Frames { .. } => Data::Frames(b),
        };
        self.made.push((*sha256, d.clone()));
        Ok(d)
    }
}
