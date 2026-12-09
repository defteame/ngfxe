// SPDX-License-Identifier: MPL-2.0

//! The tree: the rows flattened from the roots as the user expanded them, each row's view (label, badges, tones), the
//! open → tree timings and a pending selection, and the state as JSON.

use ngfxe_fw_proto::{IntegrityStateDto, NodeKindDto, PrivacyDto};

use super::*;

/// What the label of a phone's own data says.
const OWN_DATA: &str = "The phone's own data: its IMEI, its settings, a person's files";

impl Explorer {
    pub(super) fn flatten(&mut self) {
        let mut rows = Vec::with_capacity(self.rows.len().max(16));
        let roots = self.roots.clone();
        for r in &roots {
            self.push_node(r, 0, &mut rows);
        }
        self.rows = rows;
        self.rows_dirty = false;
    }

    fn push_node(&self, path: &str, depth: usize, rows: &mut Vec<RowKey>) {
        rows.push(RowKey::Node(path.to_owned(), depth));
        if !self.expanded.contains(path) {
            return;
        }
        let Some(n) = self.nodes.get(path) else { return };
        match &n.children {
            Fetch::Loading(_) => rows.push(RowKey::Loading(path.to_owned(), depth + 1)),
            Fetch::Failed(_) => rows.push(RowKey::Failed(path.to_owned(), depth + 1)),
            Fetch::Done(l) => {
                for c in &l.records {
                    self.push_node(&c.path, depth + 1, rows);
                }
                if (l.records.len() as u64) < l.total {
                    rows.push(RowKey::More(path.to_owned(), depth + 1));
                }
            }
            Fetch::NotAsked => {}
        }
        // an image's parts as views first, then its flash as it lies
        if let Some(d) = n.die.done() {
            for k in 0..d.regions.len() {
                rows.push(RowKey::Region(path.to_owned(), k, depth + 1));
            }
        }
    }

    /// Row `i` as the page draws it.
    #[must_use]
    pub fn row_view(&self, i: usize) -> Row {
        let Some(k) = self.rows.get(i) else {
            return Row::default();
        };
        let depth = u32::try_from(k.depth()).unwrap_or(u32::MAX);
        match k {
            RowKey::Node(p, _) => self.node_view(p, depth),
            RowKey::Region(p, r, _) => {
                let Some(reg) = self.die(p).and_then(|d| d.regions.get(*r)) else {
                    return Row::default();
                };
                let mut badges = Vec::new();
                if reg.privacy >= PrivacyDto::UnitData {
                    badges.push(badge(reg.privacy.name(), Tone::Privacy, String::from(OWN_DATA)));
                }
                Row {
                    kind: RowKind::Region,
                    depth,
                    label: reg.label.clone(),
                    detail: format!("0x{:08X}  {}", reg.address, human(reg.range.len())),
                    selected: self.selection == Some(Sel::Region(p.clone(), *r)),
                    badges,
                    tip: reg.note.clone(),
                    ..Row::default()
                }
            }
            RowKey::More(p, _) => {
                let (shown, total) = self
                    .nodes
                    .get(p)
                    .and_then(|n| n.children.done())
                    .map_or((0, 0), |l| (l.records.len() as u64, l.total));
                Row {
                    kind: RowKind::More,
                    depth,
                    label: format!("… {} more", total.saturating_sub(shown)),
                    ..Row::default()
                }
            }
            RowKey::Loading(_, _) => Row {
                kind: RowKind::Listing,
                depth,
                label: String::from("Listing…"),
                loading: true,
                ..Row::default()
            },
            RowKey::Failed(p, _) => {
                let why = self
                    .nodes
                    .get(p)
                    .and_then(|n| match &n.children {
                        Fetch::Failed(e) => Some(e.message.clone()),
                        _ => None,
                    })
                    .unwrap_or_default();
                Row {
                    kind: RowKind::Failed,
                    depth,
                    label: format!("Cannot list: {why}"),
                    badges: vec![badge("!", Tone::Err, why.clone())],
                    tip: why,
                    ..Row::default()
                }
            }
        }
    }

    fn node_view(&self, path: &str, depth: u32) -> Row {
        let Some(n) = self.nodes.get(path) else {
            return Row {
                depth,
                label: String::from(path),
                ..Row::default()
            };
        };
        let r = &n.record;
        let mut detail = Vec::new();
        let mut badges = Vec::new();
        let words = self.view_words(path);
        if let Some((_, holds)) = &words
            && !holds.is_empty()
        {
            detail.push(holds.clone());
        }
        if let Some(i) = &r.info {
            if let Some(f) = i.format.as_ref().filter(|_| words.is_none()) {
                detail.push(f.id.clone());
            }
            let tone = match i.outcome {
                ngfxe_fw_proto::OutcomeDto::Supported => Tone::Ok,
                ngfxe_fw_proto::OutcomeDto::Partial { .. } => Tone::Warn,
                ngfxe_fw_proto::OutcomeDto::Rejected { .. } => Tone::Err,
                _ => Tone::Dim,
            };
            badges.push(badge(i.outcome.badge(), tone, String::from(i.outcome.name())));
            let itone = match i.integrity.state {
                IntegrityStateDto::Intact => Tone::Ok,
                IntegrityStateDto::Unverified => Tone::Dim,
                IntegrityStateDto::Salvaged
                | IntegrityStateDto::Mismatch
                | IntegrityStateDto::Truncated
                | IntegrityStateDto::Damaged => Tone::Err,
            };
            badges.push(badge(
                i.integrity.state.badge(),
                itone,
                format!("Integrity: {}", i.integrity.state.id()),
            ));
        }
        if let Some(s) = r.size {
            detail.push(human(s));
        }
        // said once for a store of a phone's flash image, not on each thing in it
        let within = r.kind != NodeKindDto::View && self.image_of(path).is_some();
        if r.privacy >= PrivacyDto::UnitData && !within {
            badges.push(badge(r.privacy.name(), Tone::Privacy, String::from(OWN_DATA)));
        }
        if let Some(d) = n.die.done() {
            // what its map is: a whole die, or the MCU image alone
            let what = if d.kind == "die" {
                "DCT-4 die"
            } else {
                "DCT-4 MCU image"
            };
            badges.push(badge("die", Tone::Ok, String::from(what)));
        }
        Row {
            depth,
            label: words.as_ref().map_or_else(|| r.name.clone(), |(w, _)| String::from(*w)),
            detail: detail.join(" · "),
            expandable: n.expandable(),
            expanded: self.expanded.contains(path),
            loading: n.info.is_some() || n.children.loading() || n.die.loading(),
            selected: self.selection == Some(Sel::Node(path.to_owned())),
            view: r.kind == NodeKindDto::View,
            badges,
            tip: path.to_owned(),
            ..Row::default()
        }
    }

    /// Every root whose first rows are showing now gets its open → tree time.
    pub(super) fn settle(&mut self) {
        let done: Vec<String> = self
            .measuring
            .keys()
            .filter(|root| {
                self.nodes
                    .get(*root)
                    .is_some_and(|n| n.children.settled() && (n.die.settled() || matches!(n.die, Fetch::NotAsked)))
            })
            .cloned()
            .collect();
        for root in done {
            if let Some(t0) = self.measuring.remove(&root) {
                self.timings.push(Timing {
                    root,
                    open_to_tree_ms: self.now - t0,
                });
            }
        }
        if let Some(t) = self.pending_select.clone()
            && self.nodes.get(&t).is_some_and(NodeState::interpreted)
        {
            self.pending_select = None;
            self.select(Sel::Node(t.clone()));
            self.pending_scroll = Some(t);
        }
        // brought into view once its row is there (another selection since drops it)
        if let Some(t) = self.pending_scroll.clone() {
            match &self.selection {
                Some(Sel::Node(p)) if *p == t => {
                    if let Some(r) = self.selected_row() {
                        self.scroll_to = Some(r);
                        self.pending_scroll = None;
                    }
                }
                _ => self.pending_scroll = None,
            }
        }
    }

    /// The explorer as JSON (private: it holds paths), for the web page's test driver and `--measure`.
    #[must_use]
    pub fn state_json(&self) -> String {
        let rows: Vec<String> = (0..self.rows.len()).map(|i| self.row_view(i).label).collect();
        json!({
            "roots": self.roots,
            "rows": rows,
            "selection": self.selection.as_ref().map(|s| match s {
                Sel::Node(p) => json!({"node": p}),
                Sel::Region(p, i) => json!({"node": p, "region": i}),
            }),
            "in_flight": self.backend.in_flight(),
            "ready": self.caps.is_some(),
            "trace": self.trace.iter().map(|(m, s, d)| json!({"method": m, "sent_ms": s, "done_ms": d}))
                .collect::<Vec<_>>(),
            "timings": self.timings.iter().map(|t| json!({"root": t.root, "open_to_tree_ms": t.open_to_tree_ms}))
                .collect::<Vec<_>>(),
            "jobs": self.jobs.iter().map(|j| json!({"label": j.label, "state": j.state}))
                .collect::<Vec<_>>(),
            "log": self.log.lines().collect::<Vec<_>>(),
        })
        .to_string()
    }
}

/// A badge of `text`, `tone` and `tip`.
fn badge(text: &str, tone: Tone, tip: String) -> Badge {
    Badge {
        text: String::from(text),
        tone,
        tip,
    }
}
