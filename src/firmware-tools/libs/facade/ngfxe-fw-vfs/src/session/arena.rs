// SPDX-License-Identifier: MPL-2.0

//! The roots opened and closed, and the nodes: their records and paths, their bytes read under an operation (the
//! drive's context), the head/tail fingerprint and the full hash that find an ancestor loop.

use super::*;

impl Session {
    // ---- roots ------------------------------------------------------------------------------------------------

    /// Opens `src` as a root named `name` (a host path, a blob name); the native facade opens the file. It reads none
    /// of the root's bytes; `_ctx` keeps the signature every session operation has.
    ///
    /// # Errors
    /// [`Error::InvalidArg`] when a root of that name is open.
    pub fn open_source(&self, src: Source, name: &str, _ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
        self.add_root(name)?;
        let id = self.insert(|id| {
            (
                Node {
                    id,
                    parent: None,
                    kind: NodeKind::Root,
                    name: Name::utf8(name),
                    source: Some(src),
                    origin: Origin::Root { host: name.into() },
                    privacy: Privacy::Private,
                    path: NodePath::new(escape_host(name)),
                    depth: 0,
                },
                Session::cells(id, Place::Bytes),
            )
        });
        lock(&self.roots).push((name.to_owned(), id));
        Ok(id)
    }

    /// The roots open, by name.
    #[must_use]
    pub fn roots(&self) -> Vec<(String, NodeId)> {
        lock(&self.roots).clone()
    }

    /// Closes a root: its subtree's nodes, containers and materialised stores are released and its ids become stale
    /// (never reused).
    ///
    /// # Errors
    /// [`Error::InvalidArg`] when `root` is not an open root.
    pub fn close(&self, root: NodeId) -> Result<(), Error> {
        if !lock(&self.roots).iter().any(|(_, r)| *r == root) {
            return Err(Error::InvalidArg {
                what: "not an open root",
            });
        }
        let dropped: Vec<Arc<Slot>> = {
            let mut a = self.arena.write().unwrap_or_else(PoisonError::into_inner);
            a.iter_mut()
                .filter(|s| s.as_ref().is_some_and(|s| s.cells.root == root))
                .filter_map(Option::take)
                .collect()
        };
        lock(&self.roots).retain(|(_, r)| *r != root);
        drop(dropped); // outside the arena lock: dropping sources may release spill extents
        Ok(())
    }

    // ---- nodes --------------------------------------------------------------------------------------------------

    /// The node's immutable record: no probe, no I/O.
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a stale or unknown id.
    pub fn node(&self, n: NodeId) -> Result<Arc<Node>, Error> {
        Ok(Arc::clone(&self.slot(n)?.node))
    }

    /// The node's canonical path.
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a stale or unknown id.
    pub fn path_of(&self, n: NodeId) -> Result<NodePath, Error> {
        Ok(self.slot(n)?.node.path.clone())
    }

    fn drive(&self, ctx: &OpCtx<'_>) -> impl ngfxe_bytes::DriveCtx + '_ {
        let limits = *ctx.limits;
        DriveOwned {
            acct: Arc::clone(&self.acct),
            limits,
            cancel: ctx.cancel.clone(),
        }
    }

    /// Reads up to `n` bytes at `off` of `src`, driving a decoding source under `ctx` first.
    pub(super) fn read_part(&self, src: &Source, off: u64, n: usize, ctx: &OpCtx<'_>) -> Result<Vec<u8>, Error> {
        let len = src.len();
        let end = off.saturating_add(n as u64).min(len);
        let take = usize::try_from(end.saturating_sub(off)).unwrap_or(0);
        src.drive(end, &self.drive(ctx))?;
        let mut buf = vec![0u8; take];
        src.read_exact_at(off, &mut buf)?;
        Ok(buf)
    }

    fn fingerprint(&self, slot: &Slot, ctx: &OpCtx<'_>) -> Result<[u8; 32], Error> {
        if let Some(f) = slot.cells.fingerprint.get() {
            return Ok(*f);
        }
        let Some(src) = slot.node.source.as_ref() else {
            return Ok([0; 32]);
        };
        let len = src.len();
        let mut h = Sha256::new();
        h.update(&len.to_le_bytes());
        h.update(&self.read_part(src, 0, PROBE_WINDOW, ctx)?);
        h.update(&self.read_part(src, len.saturating_sub(PROBE_WINDOW as u64), PROBE_WINDOW, ctx)?);
        let f = h.finalize();
        Ok(*slot.cells.fingerprint.get_or_init(|| f))
    }

    fn full_hash(&self, src: &Source, ctx: &OpCtx<'_>) -> Result<[u8; 32], Error> {
        let mut h = Sha256::new();
        let len = src.len();
        let mut off = 0u64;
        while off < len {
            ctx.checkpoint(ngfxe_fw_core::Stage("vfs.hash"), off, Some(len))?;
            let part = self.read_part(src, off, 1 << 20, ctx)?;
            if part.is_empty() {
                break;
            }
            off = off.saturating_add(part.len() as u64);
            h.update(&part);
        }
        Ok(h.finalize())
    }

    /// Whether `n`'s bytes equal an ancestor's: same length, then the head/tail fingerprint, then the full SHA-256.
    pub(super) fn ancestor_loop(&self, slot: &Slot, ctx: &OpCtx<'_>) -> Result<bool, Error> {
        let Some(src) = slot.node.source.as_ref() else {
            return Ok(false);
        };
        let mut up = slot.node.parent;
        let mut mine: Option<[u8; 32]> = None;
        while let Some(p) = up {
            let ps = self.slot(p)?;
            if let Some(psrc) = ps.node.source.as_ref()
                && psrc.len() == src.len()
                && self.fingerprint(&ps, ctx)? == self.fingerprint(slot, ctx)?
            {
                let m = match mine {
                    Some(m) => m,
                    None => {
                        let m = self.full_hash(src, ctx)?;
                        mine = Some(m);
                        m
                    }
                };
                if self.full_hash(psrc, ctx)? == m {
                    return Ok(true);
                }
            }
            up = ps.node.parent;
        }
        Ok(false)
    }
}

impl ngfxe_bytes::DriveCtx for DriveOwned {
    fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    fn progress(&self, _stage: &'static str, _done: u64, _total: u64) {}

    fn charge(&self, what: &'static str, bytes: u64) -> Result<(), ngfxe_bytes::IoError> {
        BudgetDrive::new(&self.acct, &self.limits, None).charge(what, bytes)
    }

    fn release(&self, what: &'static str, bytes: u64) {
        BudgetDrive::new(&self.acct, &self.limits, None).release(what, bytes);
    }
}
