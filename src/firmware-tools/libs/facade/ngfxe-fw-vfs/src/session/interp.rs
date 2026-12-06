// SPDX-License-Identifier: MPL-2.0

//! Lazy interpretation: probe → rank → open, a failed open's outcome; the namespace an interpretation builds (its
//! directory tree from the entries' names), its shared streams materialised once, and the sibling lookup a probe sees.

use ngfxe_fw_core::format::{AMBIGUITY_WINDOW, OPEN_THRESHOLD};

use super::*;

/// The outcome a failed open leaves on a node.
fn outcome_of(e: &Error, head: &[u8]) -> Outcome {
    match e {
        Error::Unsupported {
            what, missing_feature, ..
        } => Outcome::Unsupported {
            what: what.clone(),
            missing_feature: *missing_feature,
        },
        Error::Encrypted { cipher, key, .. } => Outcome::Encrypted {
            cipher: *cipher,
            key: key.clone(),
            ranges: Vec::new(),
        },
        Error::Rejected { guard, .. } => Outcome::Rejected { guard: *guard },
        _ => Outcome::unknown_from(head),
    }
}

impl Session {
    /// The node's chosen interpretation (probing and opening it on first use).
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a stale id; I/O errors reading the probe window.
    pub fn interpretation(&self, n: NodeId, ctx: &OpCtx<'_>) -> Result<Option<Candidate>, Error> {
        let slot = self.slot(n)?;
        if let Some(c) = &slot.cells.view_format {
            return Ok(Some(c.clone()));
        }
        match &slot.cells.place {
            Place::Bytes => Ok(self.interp(&slot, None, ctx)?.format.clone()),
            Place::Given(ns) => Ok(ns.format.clone()),
            Place::Dir(..) | Place::Empty => Ok(None),
        }
    }

    pub(super) fn interp(
        &self,
        slot: &Arc<Slot>,
        forced: Option<FormatId>,
        ctx: &OpCtx<'_>,
    ) -> Result<Arc<Interp>, Error> {
        if let Some(i) = lock(&slot.cells.interp).get(&forced) {
            return Ok(Arc::clone(i));
        }
        let i = Arc::new(self.open_interp(slot, forced, ctx)?);
        let mut cache = lock(&slot.cells.interp);
        Ok(Arc::clone(cache.entry(forced).or_insert(i)))
    }

    fn open_interp(&self, slot: &Arc<Slot>, forced: Option<FormatId>, ctx: &OpCtx<'_>) -> Result<Interp, Error> {
        let node = &slot.node;
        let none = |outcome| Interp {
            format: None,
            ns: None,
            outcome,
            checks: Vec::new(),
        };
        let Some(src) = node.source.as_ref() else {
            return Ok(none(Outcome::Supported));
        };
        if node.depth.saturating_add(1) > ctx.limits.max_depth {
            ctx.emit(bound(
                codes::LIM0002.diag("the nesting depth limit is reached; the node is not descended"),
                node.id,
            ));
            return Ok(none(Outcome::Rejected {
                guard: Guard::DepthLimit,
            }));
        }
        if self.ancestor_loop(slot, ctx)? {
            ctx.emit(bound(
                codes::REG0003.diag("the node's bytes equal an ancestor's"),
                node.id,
            ));
            return Ok(none(Outcome::Rejected {
                guard: Guard::AncestorLoop,
            }));
        }
        let head = self.read_part(src, 0, PROBE_WINDOW, ctx)?;
        let len = src.len();
        let tail = if len > PROBE_WINDOW as u64 && matches!(src.cost(), Cost::Memory | Cost::Local) {
            self.read_part(src, len.saturating_sub(PROBE_WINDOW as u64), PROBE_WINDOW, ctx)?
        } else {
            Vec::new()
        };
        let parent_format = self.parent_format(node);
        let siblings = self.siblings_of(node, ctx);
        let name = node.name.display().to_owned();
        let probe = Probe {
            head: &head,
            tail: &tail,
            len,
            name: Some(&name),
            parent: parent_format,
            siblings: &siblings,
        };
        let cands: Vec<Ranked> = match forced {
            Some(id) => {
                if self.registry.format(id).is_none() {
                    ctx.emit(bound(
                        codes::REG0005.diag("the forced format is not registered"),
                        node.id,
                    ));
                    return Err(Error::NotFound);
                }
                match self.registry.probe_one(id, &probe) {
                    Some(r) => {
                        ctx.emit(bound(codes::REG0004.diag("a forced candidate was used"), node.id));
                        vec![r]
                    }
                    None => {
                        ctx.emit(bound(codes::REG0005.diag("the forced format does not apply"), node.id));
                        return Err(Error::InvalidArg {
                            what: "the forced format does not apply to this node",
                        });
                    }
                }
            }
            None => self.registry.probe(&probe),
        };
        if let [a, b, ..] = cands.as_slice()
            && a.candidate.confidence.saturating_sub(b.candidate.confidence) < AMBIGUITY_WINDOW
        {
            ctx.emit(bound(
                codes::REG0001.diag("ambiguous candidates within 10 confidence points; all stay selectable"),
                node.id,
            ));
        }
        let mut first_err: Option<Error> = None;
        let tries = cands
            .iter()
            .filter(|r| forced.is_some() || r.candidate.confidence >= OPEN_THRESHOLD)
            .take(if forced.is_some() { 1 } else { MAX_ATTEMPTS });
        for r in tries {
            ctx.checkpoint(ngfxe_fw_core::Stage("vfs.open"), 0, None)?;
            let Some(format) = self.registry.format(r.candidate.format) else {
                continue;
            };
            match format.open(src, &r.candidate, ctx) {
                Ok(c) => {
                    let container: Arc<dyn Container> = Arc::from(c);
                    let ns = self.namespace(
                        node.id,
                        node.path.as_str(),
                        Attach::Descended(forced),
                        Some(r.candidate.clone()),
                        Arc::clone(&container),
                        Vec::new(),
                        node.depth.saturating_add(1),
                        node.privacy,
                        slot.cells.root,
                        ctx,
                    );
                    let ns = match ns {
                        Ok(ns) => ns,
                        Err(e @ Error::Limit { .. }) => {
                            ctx.emit(bound(
                                codes::LIM0003.diag("entries per container exceed the limit: nothing is listed"),
                                node.id,
                            ));
                            return Err(e);
                        }
                        Err(e) => return Err(e),
                    };
                    return Ok(Interp {
                        format: Some(r.candidate.clone()),
                        outcome: container.outcome(),
                        checks: container.checks().to_vec(),
                        ns: Some(ns),
                    });
                }
                Err(Error::Cancelled) => return Err(Error::Cancelled),
                Err(e) => {
                    ctx.emit(bound(
                        codes::REG0002.diag(format!("candidate {} failed: {e}", r.candidate.format)),
                        node.id,
                    ));
                    first_err.get_or_insert(e);
                }
            }
        }
        Ok(none(first_err.map_or_else(
            || Outcome::unknown_from(&head),
            |e| outcome_of(&e, &head),
        )))
    }

    fn parent_format(&self, node: &Node) -> Option<FormatId> {
        let p = self.slot(node.parent?).ok()?;
        match &p.cells.place {
            Place::Bytes => lock(&p.cells.interp)
                .get(&None)
                .and_then(|i| i.format.as_ref().map(|c| c.format)),
            Place::Dir(ns, _) | Place::Given(ns) => ns.format.as_ref().map(|c| c.format),
            Place::Empty => None,
        }
    }

    fn siblings_of<'a>(&'a self, node: &Node, ctx: &'a OpCtx<'a>) -> Siblings<'a> {
        let site = node
            .parent
            .and_then(|p| self.slot(p).ok())
            .and_then(|p| match &p.cells.place {
                Place::Dir(ns, d) => Some((Arc::clone(ns), *d)),
                Place::Given(ns) => Some((Arc::clone(ns), 0)),
                Place::Bytes => lock(&p.cells.interp)
                    .get(&None)
                    .and_then(|i| i.ns.clone())
                    .map(|ns| (ns, 0)),
                Place::Empty => None,
            });
        Siblings {
            session: self,
            site,
            ctx,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn namespace(
        &self,
        owner: NodeId,
        owner_path: &str,
        attach: Attach,
        format: Option<Candidate>,
        container: Arc<dyn Container>,
        members: Vec<NodeId>,
        depth: u32,
        privacy: Privacy,
        root: NodeId,
        ctx: &OpCtx<'_>,
    ) -> Result<Arc<Namespace>, Error> {
        let entries = container.entries();
        ctx.limits.check_entries(entries.len() as u64)?;
        for d in container.diagnostics() {
            ctx.emit(bound(d.clone(), owner));
        }
        let (dirs, entry_site) = build_tree(entries);
        let n = dirs.len();
        let base_path = match attach {
            Attach::Descended(forced) => format!("{owner_path}{}", render_descent(forced.map(|f| f.as_str()))),
            Attach::Attached => format!("{owner_path}/"),
        };
        Ok(Arc::new(Namespace {
            owner: AtomicU64::new(owner.0),
            format,
            views: container.views().to_vec(),
            container,
            members,
            entry_site,
            kids: (0..n).map(|_| Mutex::new(Vec::new())).collect(),
            set_views: (0..n).map(|_| OnceLock::new()).collect(),
            dir_nodes: (0..n).map(|_| Mutex::new(None)).collect(),
            dirs,
            base_path,
            depth,
            privacy,
            root,
            shared: Mutex::new(BTreeMap::new()),
        }))
    }

    /// Materialises what `ns`'s container returned for a child: a window of a shared stream becomes a `Window`
    /// over the namespace's one materialisation of that stream; everything else goes to [`materialize`].
    pub(super) fn materialize_in(&self, ns: &Namespace, es: EntrySource, ctx: &OpCtx<'_>) -> Result<Source, Error> {
        match es {
            EntrySource::Shared { stream, offset, len } => {
                let whole = self.shared_source(ns, stream, ctx)?;
                Ok(Arc::new(ngfxe_bytes::Window::new(whole, offset, len)?))
            }
            other => materialize(other, &self.env()),
        }
    }

    /// Shared stream `stream` of `ns`'s container, materialised on first use. No lock is held while the container
    /// describes the stream; two racing callers may both build one, and the first stored wins (nothing is decoded
    /// before a read).
    fn shared_source(&self, ns: &Namespace, stream: u32, ctx: &OpCtx<'_>) -> Result<Source, Error> {
        if let Some(s) = lock(&ns.shared).get(&stream) {
            return Ok(Arc::clone(s));
        }
        let es = ns.container.shared_stream(stream, ctx)?;
        if matches!(es, EntrySource::Shared { .. }) {
            return Err(Error::Internal);
        }
        let src = materialize(es, &self.env())?;
        Ok(Arc::clone(lock(&ns.shared).entry(stream).or_insert(src)))
    }
}

/// Builds the directory tree of a container's entries: components from `/` and `\`, directories created at their first
/// mention, items in container order.
fn build_tree(entries: &[Entry]) -> (Vec<DirInfo>, Vec<(usize, usize)>) {
    let mut dirs = vec![DirInfo {
        name: Name::synthetic(""),
        parent: 0,
        items: Vec::new(),
        subdirs: BTreeMap::new(),
    }];
    let mut site = Vec::with_capacity(entries.len());
    for (i, e) in entries.iter().enumerate() {
        let comps = path_components(e.name.display());
        let (dir_comps, leaf_is_dir) = if e.kind == EntryKind::Dir {
            (comps.as_slice(), true)
        } else {
            (comps.split_last().map_or(&[][..], |(_, d)| d), false)
        };
        let mut d = 0usize;
        for c in dir_comps {
            d = match dirs.get(d).and_then(|x| x.subdirs.get(c)).copied() {
                Some(sd) => sd,
                None => {
                    let sd = dirs.len();
                    dirs.push(DirInfo {
                        name: Name::utf8(c),
                        parent: d,
                        items: Vec::new(),
                        subdirs: BTreeMap::new(),
                    });
                    if let Some(p) = dirs.get_mut(d) {
                        p.subdirs.insert(c.clone(), sd);
                        p.items.push(Item::Dir(sd));
                    }
                    sd
                }
            };
        }
        if leaf_is_dir {
            site.push((d, 0));
        } else if let Some(p) = dirs.get_mut(d) {
            site.push((d, p.items.len()));
            p.items.push(Item::Entry(i));
        }
    }
    (dirs, site)
}

impl SiblingLookup for Siblings<'_> {
    fn sibling(&self, name: &str) -> Option<SiblingInfo> {
        let (ns, d) = self.site.as_ref()?;
        let (_, e) = find_leaf(ns.dir(*d)?, ns.container.entries(), name)?;
        let (es, _) = ns.container.open_entry(e, self.ctx).ok()?;
        let src = self.session.materialize_in(ns, es, self.ctx).ok()?;
        let head = self.session.read_part(&src, 0, SIBLING_HEAD, self.ctx).ok()?;
        Some(SiblingInfo { len: src.len(), head })
    }
}
