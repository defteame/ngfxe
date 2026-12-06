// SPDX-License-Identifier: MPL-2.0

//! Extraction: all layout logic lives here, above the sink, so every sink produces the same tree and the same manifest.
//! Pipeline: walk → privacy gate → layout → [`SafePath`] → collisions → sink.
//!
//! It writes the selected node's entries (nested containers stay files) in the `Tree` or the `Flat` layout; a file that
//! is not intact, or content a privacy level keeps back, is recorded as skipped instead.

use std::collections::BTreeMap;

use ngfxe_digest::Sha256;
use ngfxe_fw_core::{Error, IntegrityState, NodeId, OpCtx, Privacy, Stage};

use crate::node::NodeKind;
use crate::safe_path::SafePath;
use crate::session::Session;

/// Where files go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ExtractLayout {
    /// One directory per path segment below the selected node.
    #[default]
    Tree,
    /// Every file's display name in one directory.
    Flat,
}

/// Extraction options.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtractOpts {
    /// The layout.
    pub layout: ExtractLayout,
}

/// Writes one file.
pub trait SinkWriter {
    /// Appends bytes.
    ///
    /// # Errors
    /// The host's failure.
    fn write(&mut self, data: &[u8]) -> Result<(), Error>;
    /// Completes the file (a filesystem sink renames it into place without replacing anything).
    ///
    /// # Errors
    /// The host's failure, or the name exists.
    fn commit(self: Box<Self>) -> Result<(), Error>;
}

/// Receives extraction output. A filesystem sink creates files with create-new semantics and never overwrites.
pub trait ExtractSink {
    /// Creates a directory.
    ///
    /// # Errors
    /// The host's failure.
    fn create_dir(&mut self, p: &SafePath) -> Result<(), Error>;
    /// Starts a file.
    ///
    /// # Errors
    /// The host's failure, or the name exists.
    fn create_file(&mut self, p: &SafePath, size_hint: u64) -> Result<Box<dyn SinkWriter + '_>, Error>;
    /// Ends the extraction with its manifest.
    ///
    /// # Errors
    /// The host's failure.
    fn finish(&mut self, manifest: &BundleManifest) -> Result<(), Error>;
}

/// One written file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleFile {
    /// Where it was written.
    pub path: String,
    /// The node's display name when the layout changed it.
    pub renamed_from: Option<String>,
    /// Its size.
    pub size: u64,
    /// Its SHA-256.
    pub sha256: [u8; 32],
    /// A file with the same content written earlier (not written again).
    pub same_as: Option<String>,
}

/// One node not written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleSkip {
    /// The node's display name.
    pub name: String,
    /// Why (public).
    pub reason: Box<str>,
}

/// The extraction's record: the files written and the nodes not written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BundleManifest {
    /// Files written or recorded as duplicates.
    pub files: Vec<BundleFile>,
    /// Nodes not written.
    pub skipped: Vec<BundleSkip>,
}

struct Walk<'a> {
    session: &'a Session,
    opts: &'a ExtractOpts,
    ctx: &'a OpCtx<'a>,
    manifest: BundleManifest,
    /// Case-folded target path → content hash.
    taken: BTreeMap<String, [u8; 32]>,
}

fn hash_node(session: &Session, n: NodeId, ctx: &OpCtx<'_>) -> Result<([u8; 32], u64), Error> {
    let node = session.node(n)?;
    let src = node.source.clone().ok_or(Error::InvalidArg {
        what: "a node without bytes",
    })?;
    let len = src.len();
    src.drive(
        len,
        &crate::materialize::BudgetDrive::new(session_acct(session), ctx.limits, Some(ctx.cancel)),
    )?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut off = 0u64;
    while off < len {
        ctx.checkpoint(Stage("extract.hash"), off, Some(len))?;
        let n = src.read_at(off, &mut buf)?;
        if n == 0 {
            return Err(Error::Io(ngfxe_fw_core::IoError::UnexpectedEof {
                offset: off,
                wanted: len.saturating_sub(off),
                len,
            }));
        }
        h.update(buf.get(..n).unwrap_or_default());
        off = off.saturating_add(n as u64);
    }
    Ok((h.finalize(), len))
}

fn session_acct(s: &Session) -> &crate::materialize::Accounting {
    s.accounting()
}

impl Walk<'_> {
    fn write(&mut self, n: NodeId, rel: &[String], sink: &mut dyn ExtractSink) -> Result<(), Error> {
        let node = self.session.node(n)?;
        let display = node.name.display().to_owned();
        if node.privacy >= Privacy::Secret {
            self.skip(&display, "Secret content is never written");
            return Ok(());
        }
        if node.privacy == Privacy::UnitData && !self.ctx.privacy.reveals(Privacy::UnitData) {
            self.skip(&display, "Unit data are written only with an explicit reveal");
            return Ok(());
        }
        let integrity = self.session.integrity(n, self.ctx)?;
        if !matches!(integrity.state, IntegrityState::Intact | IntegrityState::Unverified) {
            self.skip(&display, "damaged (salvage output is not built yet)");
            return Ok(());
        }
        let (sha, len) = match hash_node(self.session, n, self.ctx) {
            Ok(x) => x,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                self.skip(&display, &format!("unreadable: {e}"));
                return Ok(());
            }
        };
        let comps: Vec<String> = match self.opts.layout {
            ExtractLayout::Tree => rel.to_vec(),
            ExtractLayout::Flat => vec![display.clone()],
        };
        let mut target = SafePath::new(&comps)?;
        let renamed = (target.components().last() != Some(&display)).then(|| display.clone());
        let mut k = 0u32;
        loop {
            let key = target.to_string().to_lowercase();
            match self.taken.get(&key) {
                None => break,
                Some(h) if *h == sha => {
                    self.manifest.files.push(BundleFile {
                        path: target.to_string(),
                        renamed_from: renamed,
                        size: len,
                        sha256: sha,
                        same_as: Some(target.to_string()),
                    });
                    return Ok(());
                }
                Some(_) => {
                    k = k.saturating_add(1);
                    target = SafePath::new(&comps)?.with_suffix(&format!(".dup{k}"));
                }
            }
        }
        let src = node.source.clone().ok_or(Error::Internal)?;
        {
            let mut w = sink.create_file(&target, len)?;
            let mut buf = vec![0u8; 1 << 20];
            let mut off = 0u64;
            while off < len {
                self.ctx.checkpoint(Stage("extract.write"), off, Some(len))?;
                let got = src.read_at(off, &mut buf)?;
                if got == 0 {
                    return Err(Error::Internal);
                }
                w.write(buf.get(..got).unwrap_or_default())?;
                off = off.saturating_add(got as u64);
            }
            w.commit()?;
        }
        self.taken.insert(target.to_string().to_lowercase(), sha);
        self.manifest.files.push(BundleFile {
            path: target.to_string(),
            renamed_from: renamed,
            size: len,
            sha256: sha,
            same_as: None,
        });
        Ok(())
    }

    fn skip(&mut self, name: &str, reason: &str) {
        self.manifest.skipped.push(BundleSkip {
            name: name.to_owned(),
            reason: reason.into(),
        });
    }

    fn walk(&mut self, n: NodeId, rel: &[String], sink: &mut dyn ExtractSink) -> Result<(), Error> {
        let kids = self.session.children(n, self.ctx)?;
        for &k in kids.iter() {
            let node = self.session.node(k)?;
            if node.kind == NodeKind::View {
                continue; // extraction writes entries only
            }
            let mut path = rel.to_vec();
            path.push(node.name.display().to_owned());
            if node.source.is_some() {
                self.write(k, &path, sink)?;
            } else {
                if self.opts.layout == ExtractLayout::Tree {
                    sink.create_dir(&SafePath::new(&path)?)?;
                }
                self.walk(k, &path, sink)?;
            }
        }
        Ok(())
    }
}

impl Session {
    /// Extracts the entries of `from` into `sink` and returns the manifest the sink was given.
    ///
    /// # Errors
    /// The session's and the sink's failures; [`Error::Cancelled`].
    pub fn extract(
        &self,
        from: NodeId,
        opts: &ExtractOpts,
        sink: &mut dyn ExtractSink,
        ctx: &OpCtx<'_>,
    ) -> Result<BundleManifest, Error> {
        let mut w = Walk {
            session: self,
            opts,
            ctx,
            manifest: BundleManifest::default(),
            taken: BTreeMap::new(),
        };
        w.walk(from, &[], sink)?;
        sink.finish(&w.manifest)?;
        Ok(w.manifest)
    }
}
