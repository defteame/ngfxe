// SPDX-License-Identifier: MPL-2.0

//! The requests, sent by path and remembered by id: roots opened, linked or closed; a node's info, children, identity
//! and die map, each asked once; what the rows in view and the hex view need.

use super::*;

impl Explorer {
    pub(super) fn send(&mut self, req: Request, p: Pending) -> ReqId {
        let method = req.method();
        let id = self.backend.send(req);
        self.pending.insert(id, p);
        self.sent_at.insert(id, (method, (self.clock)()));
        id
    }

    /// Opens a host file (natively) or a browser file handed over as `handle` (the web), under its name.
    pub fn open(&mut self, root: RootSpec) {
        self.open_with(root, None);
    }

    /// Opens `root`, then the host file `mate` beside it, where it is not open: the phone's other memory (its NAND beside
    /// its NOR), after it so that it comes second.
    fn open_with(&mut self, root: RootSpec, mate: Option<String>) {
        let label = match &root {
            RootSpec::HostPath { path } => path.clone(),
            RootSpec::File { name, .. } => name.clone(),
        };
        self.say(format!("Opening {label}"));
        let started = (self.clock)();
        let _ = self.send(
            Request::Open { root },
            Pending::Open {
                label,
                started,
                beside: false,
                mate,
            },
        );
    }

    /// Opens the host file `path`, the other memory of a phone the person opened (its NAND beside its NOR), unless it is
    /// open: the selection stays where it is.
    pub(super) fn open_beside(&mut self, path: &str) {
        if self.roots.iter().any(|r| r == path) {
            return;
        }
        let root = RootSpec::HostPath { path: path.to_owned() };
        let started = (self.clock)();
        let _ = self.send(
            Request::Open { root },
            Pending::Open {
                label: path.to_owned(),
                started,
                beside: true,
                mate: None,
            },
        );
    }

    /// Opens a deep link: the file, then the node after `#` (its ancestors expanded, it selected).
    pub fn open_link(&mut self, link: DeepLink) {
        self.open_link_with(link, None);
    }

    /// Opens a deep link, then the host file `mate` beside it: the phone's other memory.
    pub fn open_link_with(&mut self, link: DeepLink, mate: Option<String>) {
        self.open_with(
            RootSpec::HostPath {
                path: link.file.clone(),
            },
            mate,
        );
        if link.node.is_some() {
            self.deep.push(link);
        }
    }

    /// Closes the root `path` and everything under it.
    pub fn close_root(&mut self, path: &str) {
        if !self.roots.iter().any(|r| r == path) {
            return;
        }
        let _ = self.send(
            Request::Close { path: path.to_owned() },
            Pending::Close(path.to_owned()),
        );
    }

    pub(super) fn forget_root(&mut self, root: &str) {
        self.roots.retain(|r| r != root);
        let under = |p: &str| p == root || p.starts_with(&format!("{root}!")) || p.starts_with(&format!("{root}/"));
        let gone: Vec<String> = self.nodes.keys().filter(|p| under(p)).cloned().collect();
        for p in &gone {
            self.nodes.remove(p);
        }
        self.expanded.retain(|p| !under(p));
        if self.compared.as_ref().is_some_and(|c| under(&c.a) || under(&c.b)) {
            self.compared = None;
            self.phone_changes += 1;
        }
        if self.selection.as_ref().is_some_and(|s| under(s.path())) {
            self.selection = None;
            let cancel = self.hex.set_target(None);
            for id in cancel {
                self.backend.cancel(id);
            }
        }
        self.rows_dirty = true;
    }

    pub(super) fn ensure_info(&mut self, path: &str) {
        let Some(n) = self.nodes.get(path) else { return };
        if n.interpreted() || n.info.is_some() || n.info_error.is_some() {
            return;
        }
        let id = self.send(Request::Info { path: path.to_owned() }, Pending::Info(path.to_owned()));
        if let Some(n) = self.nodes.get_mut(path) {
            n.info = Some(id);
        }
    }

    pub(super) fn ensure_children(&mut self, path: &str) {
        let Some(n) = self.nodes.get(path) else { return };
        if !matches!(n.children, Fetch::NotAsked) {
            return;
        }
        let id = self.send(
            Request::Children {
                path: path.to_owned(),
                page: Page::first(CHILD_PAGE),
            },
            Pending::Children(path.to_owned()),
        );
        if let Some(n) = self.nodes.get_mut(path) {
            n.children = Fetch::Loading(id);
        }
    }

    pub(super) fn ensure_identify(&mut self, path: &str) {
        let Some(n) = self.nodes.get(path) else { return };
        if !matches!(n.identify, Fetch::NotAsked) || n.record.size.is_none() {
            return;
        }
        let id = self.send(
            Request::Identify { path: path.to_owned() },
            Pending::Identify(path.to_owned()),
        );
        if let Some(n) = self.nodes.get_mut(path) {
            n.identify = Fetch::Loading(id);
        }
    }

    pub(super) fn ensure_die(&mut self, path: &str) {
        let Some(n) = self.nodes.get(path) else { return };
        let root = n.record.depth == 0 && n.record.size.is_some();
        if !matches!(n.die, Fetch::NotAsked) || !(root || n.may_be_die()) {
            return;
        }
        let id = self.send(Request::Die { path: path.to_owned() }, Pending::Die(path.to_owned()));
        if let Some(n) = self.nodes.get_mut(path) {
            n.die = Fetch::Loading(id);
        }
        self.rows_dirty = true;
    }

    /// The rows now in view ask for what they lack: their interpretation, at most [`INFO_IN_FLIGHT`] at a time.
    pub fn want_info(&mut self, rows: &[usize]) {
        let mut busy = self.pending.values().filter(|p| matches!(p, Pending::Info(_))).count();
        for i in rows {
            if busy >= INFO_IN_FLIGHT {
                break;
            }
            if let Some(RowKey::Node(p, _)) = self.rows.get(*i).cloned()
                && self.nodes.get(&p).is_some_and(|n| !n.interpreted() && n.info.is_none())
            {
                self.ensure_info(&p);
                busy += 1;
            }
        }
    }

    /// The hex view shows view offsets `visible`: ask for the pages it lacks.
    pub fn want_bytes(&mut self, visible: std::ops::Range<u64>) {
        let Some(t) = self.hex.target().cloned() else { return };
        for (p, range) in self.hex.wanted(visible) {
            let id = self.send(
                Request::Read {
                    path: t.path.clone(),
                    range,
                },
                Pending::Read(p),
            );
            self.hex.loading_page(p, id);
        }
    }
}
