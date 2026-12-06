// SPDX-License-Identifier: MPL-2.0

//! The listings: a node's sites and their children (views first, then entries in container order), the
//! set views matched per directory, and each child made on first listing, once, with its path, its
//! duplicate index and its origin.

use super::*;

impl Session {
    fn sites(&self, slot: &Arc<Slot>, ctx: &OpCtx<'_>) -> Result<Vec<Site>, Error> {
        Ok(match &slot.cells.place {
            Place::Bytes => self
                .interp(slot, None, ctx)?
                .ns
                .iter()
                .map(|ns| Site(Arc::clone(ns), 0))
                .collect(),
            Place::Dir(ns, d) => vec![Site(Arc::clone(ns), *d)],
            Place::Given(ns) => vec![Site(Arc::clone(ns), 0)],
            Place::Empty => Vec::new(),
        })
    }

    pub(super) fn set_matches<'n>(&self, ns: &'n Namespace, d: usize) -> &'n [SetMatch] {
        let Some(cell) = ns.set_views.get(d) else {
            return &[];
        };
        cell.get_or_init(|| {
            let Some(dir) = ns.dir(d) else {
                return Vec::new();
            };
            let entries = ns.container.entries();
            let views: Vec<DirEntryView> = dir
                .items
                .iter()
                .enumerate()
                .map(|(i, it)| match *it {
                    Item::Dir(sd) => DirEntryView {
                        name: ns.dir(sd).map_or_else(|| Name::synthetic("?"), |x| x.name.clone()),
                        kind: EntryKind::Dir,
                        len: 0,
                        index: i as u32,
                    },
                    Item::Entry(e) => DirEntryView {
                        name: leaf_name(entries.get(e)),
                        kind: entries.get(e).map_or(EntryKind::File, |x| x.kind),
                        len: entries.get(e).and_then(|x| x.len).unwrap_or(0),
                        index: i as u32,
                    },
                })
                .collect();
            let node = ns.dir_nodes.get(d).and_then(|m| *lock(m)).unwrap_or_else(|| ns.owner());
            let view = DirView { node, entries: &views };
            let mut out = Vec::new();
            for (set, f) in self.registry.sets().iter().enumerate() {
                let mut c = Vec::new();
                f.probe_set(&view, &mut c);
                c.sort_by_key(|x| std::cmp::Reverse(x.confidence));
                if let Some(candidate) = c.into_iter().next() {
                    out.push(SetMatch { set, candidate });
                }
            }
            out
        })
    }

    /// The node of item `item` of directory `d`: its position among the directory's children is after the container's
    /// views (the top directory's) and the set views matched there, as [`Session::site_kids`] orders them.
    pub(super) fn item_child(
        &self,
        ns: &Arc<Namespace>,
        d: usize,
        item: usize,
        ctx: &OpCtx<'_>,
    ) -> Result<NodeId, Error> {
        let views = if d == 0 { ns.views.len() } else { 0 };
        let sets = self.set_matches(ns, d).len();
        self.ns_child(ns, d, views.saturating_add(sets).saturating_add(item), ctx)
    }

    pub(super) fn site_kids(&self, site: &Site) -> Vec<Kid> {
        let Site(ns, d) = site;
        let mut v = Vec::new();
        if *d == 0 {
            v.extend((0..ns.views.len()).map(Kid::ContainerView));
        }
        v.extend((0..self.set_matches(ns, *d).len()).map(Kid::SetView));
        if let Some(dir) = ns.dir(*d) {
            v.extend(dir.items.iter().copied().map(Kid::Item));
        }
        v
    }

    /// The node's children in total (views first, then entries).
    ///
    /// # Errors
    /// As [`Session::children_page`].
    pub fn child_count(&self, n: NodeId, ctx: &OpCtx<'_>) -> Result<u64, Error> {
        let slot = self.slot(n)?;
        let mut total = 0u64;
        for s in self.sites(&slot, ctx)? {
            total = total.saturating_add(self.site_kids(&s).len() as u64);
        }
        Ok(total)
    }

    /// A page of the node's children: views first, then entries in container order; only the page's nodes are
    /// created.
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a stale id; an error opening a child.
    pub fn children_page(&self, n: NodeId, offset: u64, limit: u32, ctx: &OpCtx<'_>) -> Result<ChildPage, Error> {
        let slot = self.slot(n)?;
        let mut all: Vec<(Site, usize)> = Vec::new();
        for s in self.sites(&slot, ctx)? {
            let k = self.site_kids(&s).len();
            all.extend((0..k).map(|i| (s.clone(), i)));
        }
        let total = all.len() as u64;
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(all.len());
        let end = start.saturating_add(limit as usize).min(all.len());
        let mut ids = Vec::with_capacity(end.saturating_sub(start));
        for (Site(ns, d), pos) in all.get(start..end).unwrap_or_default() {
            ids.push(self.ns_child(ns, *d, *pos, ctx)?);
        }
        Ok(ChildPage {
            total,
            offset,
            ids: Arc::from(ids),
        })
    }

    /// Every child: O(children) nodes are created; tree views page instead.
    ///
    /// # Errors
    /// As [`Session::children_page`].
    pub fn children(&self, n: NodeId, ctx: &OpCtx<'_>) -> Result<Arc<[NodeId]>, Error> {
        Ok(self.children_page(n, 0, u32::MAX, ctx)?.ids)
    }

    pub(super) fn ns_child(&self, ns: &Arc<Namespace>, d: usize, pos: usize, ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
        if let Some(Some(id)) = ns.kids.get(d).and_then(|k| lock(k).get(pos).copied()) {
            return Ok(id);
        }
        let kids = self.site_kids(&Site(Arc::clone(ns), d));
        let kid = kids
            .get(pos)
            .cloned()
            .ok_or(Error::InvalidArg { what: "child position" })?;
        let id = self.make_ns_child(ns, d, &kid, ctx)?;
        let cell = ns.kids.get(d).ok_or(Error::Internal)?;
        let mut k = lock(cell);
        if k.len() <= pos {
            k.resize(pos.saturating_add(1), None);
        }
        Ok(match k.get_mut(pos) {
            Some(Some(existing)) => *existing,
            Some(slot) => {
                *slot = Some(id);
                id
            }
            None => id,
        })
    }

    /// The node a directory of a namespace hangs off.
    fn dir_parent(&self, ns: &Namespace, d: usize) -> NodeId {
        if d == 0 {
            ns.owner()
        } else {
            ns.dir_nodes.get(d).and_then(|m| *lock(m)).unwrap_or_else(|| ns.owner())
        }
    }

    fn child_path(&self, ns: &Namespace, d: usize, seg: &str) -> Result<(String, u32), Error> {
        if d == 0 {
            let depth = ns.depth;
            return Ok((format!("{}{seg}", ns.base_path), depth));
        }
        let parent = self.slot(self.dir_parent(ns, d))?;
        Ok((format!("{}/{seg}", parent.node.path.as_str()), parent.node.depth))
    }

    fn dup_index(ns: &Namespace, d: usize, item: usize) -> u32 {
        let Some(dir) = ns.dir(d) else {
            return 1;
        };
        let name_of = |it: &Item| -> String {
            match *it {
                Item::Dir(sd) => ns.dir(sd).map(|x| x.name.display().to_owned()).unwrap_or_default(),
                Item::Entry(e) => leaf_name(ns.container.entries().get(e)).display().to_owned(),
            }
        };
        let Some(me) = dir.items.get(item) else {
            return 1;
        };
        let mine = name_of(me);
        (dir.items.iter().take(item).filter(|it| name_of(it) == mine).count() as u32).saturating_add(1)
    }

    fn make_ns_child(&self, ns: &Arc<Namespace>, d: usize, kid: &Kid, ctx: &OpCtx<'_>) -> Result<NodeId, Error> {
        let parent = self.dir_parent(ns, d);
        match *kid {
            Kid::ContainerView(i) => {
                let desc = ns.views.get(i).cloned().ok_or(Error::Internal)?;
                let content = ns.container.open_view(i, desc.arg.as_deref(), ctx)?;
                let seg = render_view(desc.name, desc.arg.as_deref());
                let (path, depth) = self.child_path(ns, d, &seg)?;
                let source = content.source.map(|s| self.materialize_in(ns, s, ctx)).transpose()?;
                let origin = self.convert_origin(ns, content.origin, ctx)?;
                let name = Name::synthetic(&seg);
                let place_ns = match content.container {
                    Some(c) => Some(self.namespace(
                        NodeId(0),
                        &path,
                        Attach::Attached,
                        ns.format.clone(),
                        Arc::from(c),
                        Vec::new(),
                        depth,
                        ns.privacy,
                        ns.root(),
                        ctx,
                    )?),
                    None => None,
                };
                Ok(self.insert(|id| {
                    let place = match (place_ns, &source) {
                        (Some(pns), _) => {
                            pns.set_owner(id);
                            Place::Given(pns)
                        }
                        (None, Some(_)) => Place::Bytes,
                        (None, None) => Place::Empty,
                    };
                    (
                        Node {
                            id,
                            parent: Some(parent),
                            kind: NodeKind::View,
                            name,
                            source,
                            origin,
                            privacy: ns.privacy,
                            path: NodePath::new(path),
                            depth,
                        },
                        Session::cells(ns.root(), place),
                    )
                }))
            }
            Kid::SetView(k) => {
                let m = self.set_matches(ns, d).get(k).cloned().ok_or(Error::Internal)?;
                let set = self.registry.sets().get(m.set).ok_or(Error::Internal)?;
                let resolver = Resolver {
                    session: self,
                    ns: Arc::clone(ns),
                    dir: d,
                    ctx,
                    members: Mutex::new(Vec::new()),
                };
                let container = set.open_set(&resolver, &m.candidate, ctx)?;
                let members = lock(&resolver.members).clone();
                let seg = render_view(set.view(), None);
                let (path, depth) = self.child_path(ns, d, &seg)?;
                let set_ns = self.namespace(
                    NodeId(0),
                    &path,
                    Attach::Attached,
                    Some(m.candidate.clone()),
                    Arc::from(container),
                    members,
                    depth,
                    ns.privacy,
                    ns.root(),
                    ctx,
                )?;
                let cand = m.candidate.clone();
                let id = self.insert(|id| {
                    set_ns.set_owner(id);
                    let mut cells = Session::cells(ns.root(), Place::Given(set_ns));
                    cells.view_format = Some(cand);
                    (
                        Node {
                            id,
                            parent: Some(parent),
                            kind: NodeKind::View,
                            name: Name::synthetic(&seg),
                            source: None,
                            origin: Origin::None,
                            privacy: ns.privacy,
                            path: NodePath::new(path),
                            depth,
                        },
                        cells,
                    )
                });
                Ok(id)
            }
            Kid::Item(Item::Dir(sd)) => {
                let dir = ns.dir(sd).ok_or(Error::Internal)?;
                let item = ns
                    .dir(d)
                    .and_then(|x| x.items.iter().position(|it| *it == Item::Dir(sd)))
                    .unwrap_or(0);
                let seg = render_entry(&dir.name, Session::dup_index(ns, d, item));
                let (path, depth) = self.child_path(ns, d, &seg)?;
                let ns2 = Arc::clone(ns);
                let id = self.insert(|id| {
                    (
                        Node {
                            id,
                            parent: Some(parent),
                            kind: NodeKind::Entry,
                            name: dir.name.clone(),
                            source: None,
                            origin: Origin::None,
                            privacy: ns.privacy,
                            path: NodePath::new(path),
                            depth,
                        },
                        Session::cells(ns.root(), Place::Dir(ns2, sd)),
                    )
                });
                if let Some(m) = ns.dir_nodes.get(sd) {
                    lock(m).get_or_insert(id);
                }
                Ok(id)
            }
            Kid::Item(Item::Entry(e)) => {
                let entry = ns.container.entries().get(e).cloned().ok_or(Error::Internal)?;
                let item = ns.entry_site.get(e).map_or(0, |s| s.1);
                let seg = render_entry(&leaf_name(Some(&entry)), Session::dup_index(ns, d, item));
                let (path, depth) = self.child_path(ns, d, &seg)?;
                let (es, eo) = ns.container.open_entry(e, ctx)?;
                let kind = if matches!(eo, EntryOrigin::Alias { .. }) || entry.kind == EntryKind::Alias {
                    NodeKind::Alias
                } else {
                    NodeKind::Entry
                };
                let (source, origin) = (self.materialize_in(ns, es, ctx)?, self.convert_origin(ns, eo, ctx)?);
                let checks = entry.checks.clone();
                let privacy = entry.privacy.max(ns.privacy);
                let name = leaf_name(Some(&entry));
                Ok(self.insert(|id| {
                    let mut cells = Session::cells(ns.root(), Place::Bytes);
                    cells.entry_checks = checks;
                    (
                        Node {
                            id,
                            parent: Some(parent),
                            kind,
                            name,
                            source: Some(source),
                            origin,
                            privacy,
                            path: NodePath::new(path),
                            depth,
                        },
                        cells,
                    )
                }))
            }
        }
    }

    fn convert_origin(&self, ns: &Arc<Namespace>, o: EntryOrigin, ctx: &OpCtx<'_>) -> Result<Origin, Error> {
        let owner = ns.owner();
        Ok(match o {
            EntryOrigin::Window { offset } => Origin::Window { parent: owner, offset },
            EntryOrigin::Decoded { codec, input } => Origin::Decoded {
                parent: owner,
                codec,
                input,
            },
            EntryOrigin::Transformed { xform } => Origin::Transformed { parent: owner, xform },
            EntryOrigin::Assembled { parts } => Origin::Assembled {
                parts: parts
                    .into_iter()
                    .map(|(p, r, off)| {
                        let node = match p {
                            PartRef::SelfSource => owner,
                            PartRef::Member(MemberId(m)) => ns.members.get(m as usize).copied().unwrap_or(owner),
                        };
                        (node, r, off)
                    })
                    .collect(),
            },
            EntryOrigin::Alias { entry } => {
                let (d, item) = ns.entry_site.get(entry).copied().ok_or(Error::Internal)?;
                // the target's node, created on demand through the namespace
                let target = self.item_child(ns, d, item, ctx)?;
                Origin::Alias { target }
            }
        })
    }
}
