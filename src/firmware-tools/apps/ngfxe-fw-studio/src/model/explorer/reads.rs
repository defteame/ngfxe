// SPDX-License-Identifier: MPL-2.0

//! What the page reads (roots, nodes, the selection, rows, requests in flight, reveals, the notice, die maps), the
//! finished exports taken and saved, and a line said.

use super::*;

impl Explorer {
    /// The backend's own words (`Native · 3 workers`).
    #[must_use]
    pub fn backend_text(&self) -> String {
        self.backend.describe()
    }

    /// What the engine offers, once it said.
    #[must_use]
    pub fn capabilities(&self) -> Option<&Capabilities> {
        self.caps.as_deref()
    }

    /// The open roots' paths.
    #[must_use]
    pub fn roots(&self) -> &[String] {
        &self.roots
    }

    /// What is known of a node.
    #[must_use]
    pub fn node(&self, path: &str) -> Option<&NodeState> {
        self.nodes.get(path)
    }

    /// The selection.
    #[must_use]
    pub fn selection(&self) -> Option<&Sel> {
        self.selection.as_ref()
    }

    /// The flattened rows.
    #[must_use]
    pub fn rows(&self) -> &[RowKey] {
        &self.rows
    }

    /// Requests in flight (the backend's count).
    #[must_use]
    pub fn in_flight(&self) -> usize {
        self.backend.in_flight()
    }

    /// Whether nothing is on its way and nothing waits to be asked (a shot's cue to draw).
    #[must_use]
    pub fn idle(&self) -> bool {
        self.backend.in_flight() == 0 && self.pending.is_empty() && self.deep.is_empty()
    }

    /// Whether `path` has its unit-data bytes revealed.
    #[must_use]
    pub fn revealed(&self, path: &str) -> bool {
        self.reveal.contains(path)
    }

    /// Nodes revealed.
    #[must_use]
    pub fn reveal_count(&self) -> usize {
        self.reveal.len()
    }

    /// A row to bring into view this frame (once).
    pub fn take_scroll(&mut self) -> Option<usize> {
        self.scroll_to.take()
    }

    /// A one-line notice for the status line (the last thing that happened).
    #[must_use]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// The die map of `path`, when it has one.
    #[must_use]
    pub fn die(&self, path: &str) -> Option<&DieReport> {
        self.nodes.get(path).and_then(|n| n.die.done()).map(|b| &**b)
    }

    /// Finished exports for the host to write or hand over.
    pub fn take_finished(&mut self) -> Vec<Finished> {
        std::mem::take(&mut self.finished)
    }

    /// The host wrote a finished export (or could not).
    pub fn saved(&mut self, id: ReqId, result: Result<String, String>) {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
            j.state = match result {
                Ok(text) => JobState::Done {
                    text,
                    written: matches!(j.dest, Dest::File(_)),
                },
                Err(why) => JobState::Failed { why },
            };
        }
    }

    pub(super) fn say(&mut self, line: String) {
        self.log.push(line.clone());
        self.notice = Some(line);
    }
}
