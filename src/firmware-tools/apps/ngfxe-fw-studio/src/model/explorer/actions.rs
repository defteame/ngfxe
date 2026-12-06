// SPDX-License-Identifier: MPL-2.0

//! What the user does: select, toggle, list more, click or move to a row, reveal (per node, never persisted), export,
//! cancel a job, clear the jobs.

use super::*;

impl Explorer {
    /// Selects `sel`: asks for what its views need and points the hex view at it.
    pub fn select(&mut self, sel: Sel) {
        let path = sel.path().to_owned();
        self.ensure_info(&path);
        self.ensure_identify(&path);
        self.ensure_die(&path);
        self.selection = Some(sel);
        self.retarget_hex();
        self.rows_dirty = true;
    }

    pub(super) fn retarget_hex(&mut self) {
        let t = self.selection.as_ref().and_then(|s| {
            let n = self.nodes.get(s.path())?;
            let size = n.record.size?;
            let reveal = self.reveal.contains(s.path());
            let die = n.die.done();
            Some(match s {
                Sel::Node(p) => HexTarget {
                    path: p.clone(),
                    start: 0,
                    len: size,
                    address: die.map_or(0, |d| u64::from(d.base)),
                    reveal,
                },
                Sel::Region(p, i) => {
                    let r = die?.regions.get(*i)?;
                    HexTarget {
                        path: p.clone(),
                        start: r.range.start,
                        len: r.range.len(),
                        address: u64::from(r.address),
                        reveal,
                    }
                }
            })
        });
        for id in self.hex.set_target(t) {
            self.backend.cancel(id);
        }
    }

    /// Expands or collapses the node `path`.
    pub fn toggle(&mut self, path: &str) {
        if self.expanded.remove(path) {
            self.rows_dirty = true;
            return;
        }
        self.expanded.insert(path.to_owned());
        self.ensure_info(path);
        self.ensure_children(path);
        self.ensure_die(path);
        self.rows_dirty = true;
    }

    /// Lists the next page of `path`'s children (the "more" row).
    pub fn more(&mut self, path: &str) {
        if self
            .pending
            .values()
            .any(|p| matches!(p, Pending::Children(x) if x == path))
        {
            return; // on its way
        }
        let Some(l) = self.nodes.get(path).and_then(|n| n.children.done()).cloned() else {
            return;
        };
        let id = self.send(
            Request::Children {
                path: path.to_owned(),
                page: Page {
                    offset: l.records.len() as u64,
                    limit: CHILD_PAGE,
                },
            },
            Pending::Children(path.to_owned()),
        );
        let _ = id;
    }

    /// Acts on row `i` as a click would.
    pub fn select_row(&mut self, i: usize) {
        match self.rows.get(i).cloned() {
            Some(RowKey::Node(p, _)) => self.select(Sel::Node(p)),
            Some(RowKey::Region(p, k, _)) => self.select(Sel::Region(p, k)),
            Some(RowKey::More(p, _)) => self.more(&p),
            _ => {}
        }
    }

    /// Expands or collapses row `i`.
    pub fn toggle_row(&mut self, i: usize) {
        if let Some(RowKey::Node(p, _)) = self.rows.get(i).cloned() {
            self.toggle(&p);
        }
    }

    /// The selected row's index.
    #[must_use]
    pub fn selected_row(&self) -> Option<usize> {
        let s = self.selection.as_ref()?;
        self.rows.iter().position(|r| match (r, s) {
            (RowKey::Node(p, _), Sel::Node(q)) => p == q,
            (RowKey::Region(p, k, _), Sel::Region(q, j)) => p == q && k == j,
            _ => false,
        })
    }

    /// Moves the selection `delta` rows (the arrow keys).
    pub fn move_selection(&mut self, delta: isize) {
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        let at = self.selected_row().map_or(0, |i| {
            let j = i as isize + delta;
            j.clamp(0, n as isize - 1) as usize
        });
        self.select_row(at);
        self.scroll_to = Some(at);
    }

    /// Reveals (or masks again) the unit-data bytes of `path` after the user confirmed; never persisted.
    pub fn set_reveal(&mut self, path: &str, on: bool) {
        let changed = if on {
            self.reveal.insert(path.to_owned())
        } else {
            self.reveal.remove(path)
        };
        if changed {
            self.say(format!(
                "{} the unit data of {}",
                if on { "Revealed" } else { "Masked" },
                self.nodes.get(path).map_or(path, |n| n.record.name.as_str())
            ));
            self.retarget_hex();
        }
    }

    /// Exports the selection's bytes (a node whole, a region as its range) to `dest`; unit data revealed only when the
    /// node is revealed and `with_unit_data` (the user's second confirmation).
    pub fn export(&mut self, dest: Dest, with_unit_data: bool) -> Option<ReqId> {
        let sel = self.selection.clone()?;
        let path = sel.path().to_owned();
        let n = self.nodes.get(&path)?;
        n.record.size?;
        let (range, what) = match &sel {
            Sel::Node(_) => (None, n.record.name.clone()),
            Sel::Region(_, i) => {
                let r = n.die.done()?.regions.get(*i)?;
                (Some(r.range), format!("{} of {}", r.label, n.record.name))
            }
        };
        let reveal = with_unit_data && self.reveal.contains(&path);
        let id = self.send(Request::Export { path, range, reveal }, Pending::Export);
        self.jobs.push(Job {
            id,
            label: format!("Export {what}{}", if reveal { " (unit data revealed)" } else { "" }),
            dest,
            progress: (0, None),
            state: JobState::Running,
        });
        Some(id)
    }

    /// Cancels a job.
    pub fn cancel_job(&mut self, id: ReqId) {
        self.backend.cancel(id);
    }

    /// Drops the finished jobs from the list.
    pub fn clear_jobs(&mut self) {
        self.jobs.retain(|j| j.state == JobState::Running);
    }
}
