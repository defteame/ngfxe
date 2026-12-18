// SPDX-License-Identifier: MPL-2.0

//! What came back: the poll that applies the backend's answers (dropping stale ones), the diagnostics kept, the answer
//! per request kind, and a deep link's node reached.

use super::*;

impl Explorer {
    /// The clock for the timings, in milliseconds (natively an `Instant`, on the web `performance.now()`; without one
    /// every timing is 0).
    pub fn set_clock(&mut self, clock: Box<dyn Fn() -> f64>) {
        self.clock = clock;
    }

    /// Applies what the backend answered since the last call.
    pub fn poll(&mut self) {
        self.now = (self.clock)();
        for m in self.backend.poll() {
            match m {
                BackendMsg::Notice(Notice::Ready(c)) => self.caps = Some(c),
                BackendMsg::Notice(Notice::WorkerRestarted) => {
                    self.say(String::from("Restarted; files reopened"));
                }
                BackendMsg::Notice(Notice::Failed(e)) => self.say(format!("The engine failed: {e}")),
                BackendMsg::Event(id, Event::Progress { done, total, .. }) => {
                    if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                        j.progress = (done, total);
                    }
                }
                BackendMsg::Done(id, a) => self.done(id, a),
            }
        }
        if self.rows_dirty {
            self.flatten();
        }
        self.settle();
    }

    fn keep_diagnostics(&mut self, t: &Terminal) {
        let ds = match t {
            Terminal::Ok(r) => &r.diagnostics,
            Terminal::Err(e) => &e.diagnostics,
        };
        for d in ds {
            if let Some(n) = d.path.as_ref().and_then(|p| self.nodes.get_mut(p)) {
                n.diagnostics.push(d.clone());
            }
            self.diagnostics.push_back(d.clone());
            self.diagnostics_total += 1;
        }
        while self.diagnostics.len() > DIAG_KEEP {
            self.diagnostics.pop_front();
        }
    }

    fn done(&mut self, id: ReqId, a: Answer) {
        if let Some((m, t)) = self.sent_at.remove(&id) {
            self.trace.push_back((m, t, self.now));
            while self.trace.len() > TRACE_KEEP {
                self.trace.pop_front();
            }
        }
        let Some(p) = self.pending.remove(&id) else {
            return; // a stale answer (its node closed): dropped
        };
        self.keep_diagnostics(&a.terminal);
        match p {
            Pending::Open {
                label,
                started,
                beside,
                mate,
            } => self.opened(&a.terminal, label, started, beside, mate),
            Pending::Info(path) => {
                if let Some(n) = self.nodes.get_mut(&path) {
                    n.info = None;
                    match is_ok(&a.terminal) {
                        Ok(Body::Node(r)) => n.record = (**r).clone(),
                        Ok(_) => {}
                        Err(e) => n.info_error = Some(e.clone()),
                    }
                    self.rows_dirty = true;
                }
                // a node the selection is on: what its views need now that it is interpreted
                if self.selection.as_ref().is_some_and(|s| s.path() == path) {
                    self.ensure_identify(&path);
                    self.ensure_die(&path);
                    self.ensure_files(&path);
                    self.retarget_hex();
                }
                // a deep link's node that is not there: said, and the deepest node that is shown instead
                if self.pending_select.as_deref() == Some(path.as_str())
                    && let Terminal::Err(e) = &a.terminal
                {
                    self.pending_select = None;
                    self.nodes.remove(&path);
                    self.say(format!("Cannot show {}: {}", self.called(&path), e.message));
                    let deepest = self
                        .roots
                        .iter()
                        .filter(|r| path.starts_with(r.as_str()))
                        .flat_map(|r| ancestors(r, &path))
                        .filter(|p| self.nodes.get(p).is_some_and(|n| n.info_error.is_none()))
                        .max_by_key(String::len);
                    if let Some(d) = deepest {
                        self.select(Sel::Node(d));
                    }
                }
            }
            Pending::Children(path) => {
                let Some(n) = self.nodes.get_mut(&path) else { return };
                match is_ok(&a.terminal) {
                    Ok(Body::Listing(l)) => {
                        let mut merged = match std::mem::take(&mut n.children) {
                            Fetch::Done(mut old) if l.offset > 0 => {
                                old.records.extend(l.records.iter().cloned());
                                old.total = l.total;
                                old
                            }
                            _ => l.clone(),
                        };
                        merged.offset = 0;
                        n.children = Fetch::Done(merged);
                        for r in &l.records {
                            match self.nodes.get_mut(&r.path) {
                                // an interpreted record is never replaced by a listing's
                                Some(k) if k.interpreted() && r.info.is_none() => {}
                                Some(k) => k.record = r.clone(),
                                None => {
                                    self.nodes.insert(r.path.clone(), NodeState::new(r.clone()));
                                }
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(e) => n.children = Fetch::Failed(e.clone()),
                }
                self.rows_dirty = true;
            }
            Pending::Identify(path) => {
                let Some(n) = self.nodes.get_mut(&path) else { return };
                n.identify = match is_ok(&a.terminal) {
                    Ok(Body::Identify(r)) => Fetch::Done(r.clone()),
                    Ok(_) => Fetch::NotAsked,
                    Err(e) => Fetch::Failed(e.clone()),
                };
                self.ensure_die(&path);
                self.rows_dirty = true;
            }
            Pending::Die(path) => {
                let Some(n) = self.nodes.get_mut(&path) else { return };
                n.die = match is_ok(&a.terminal) {
                    Ok(Body::Die(r)) => Fetch::Done(r.clone()),
                    Ok(_) => Fetch::NotAsked,
                    Err(e) => Fetch::Failed(e.clone()),
                };
                if self.selection.as_ref().is_some_and(|s| s.path() == path) {
                    self.retarget_hex();
                }
                self.rows_dirty = true;
            }
            Pending::Files(path) => {
                let Some(n) = self.nodes.get_mut(&path) else { return };
                // asked again since: another memory of the phone was opened or closed
                if !matches!(n.files, Fetch::Loading(asked) if asked == id) {
                    return;
                }
                n.files = match is_ok(&a.terminal) {
                    Ok(Body::Files(f)) => Fetch::Done(f.clone()),
                    Ok(_) => Fetch::NotAsked,
                    Err(e) => Fetch::Failed(e.clone()),
                };
                self.phone_changes += 1;
            }
            Pending::Records(path) => {
                let Some(n) = self.nodes.get_mut(&path) else { return };
                if !matches!(n.records, Fetch::Loading(asked) if asked == id) {
                    return;
                }
                n.records = match is_ok(&a.terminal) {
                    Ok(Body::Records(r)) => Fetch::Done(r.clone()),
                    Ok(_) => Fetch::NotAsked,
                    Err(e) => Fetch::Failed(e.clone()),
                };
                self.phone_changes += 1;
            }
            Pending::Structure => self.structured(id, &a.terminal),
            Pending::Compare => self.held_against(id, &a.terminal),
            Pending::Preview(path) => {
                // closed since it was asked for
                if self.image_of(&path).is_none() {
                    return;
                }
                let got = match (is_ok(&a.terminal), a.data.into_iter().next()) {
                    (Ok(Body::Read(_)), Some(bytes)) => Ok(bytes),
                    (Err(e), _) => Err(e.message.clone()),
                    _ => Err(String::from("No bytes came back")),
                };
                self.previews.push((path, got));
            }
            Pending::Read(page) => {
                if self.hex.owns(id) != Some(page) {
                    return;
                }
                match (is_ok(&a.terminal), a.data.into_iter().next()) {
                    (Ok(Body::Read(r)), Some(bytes)) => self.hex.ready(
                        page,
                        PageData {
                            start: r.range.start,
                            bytes,
                            holes: r.holes.clone(),
                        },
                    ),
                    (Err(e), _) if e.status != Status::Cancelled => self.hex.failed(page, e.clone()),
                    _ => self.hex.failed(page, ErrorDoc::cancelled()),
                }
            }
            Pending::Export => {
                let Some(k) = self.jobs.iter().position(|j| j.id == id) else {
                    return;
                };
                match (is_ok(&a.terminal), a.data.into_iter().next()) {
                    (Ok(Body::Export(x)), Some(bytes)) => {
                        let job = &mut self.jobs[k];
                        job.progress = (x.range.len(), Some(x.range.len()));
                        job.state = JobState::Done {
                            text: format!("{} ready", human(x.range.len())),
                            written: false,
                        };
                        self.finished.push(Finished {
                            id,
                            dest: job.dest.clone(),
                            called: job.file.clone().unwrap_or_else(|| x.name.clone()),
                            name: x.name.clone(),
                            time: x.time.clone(),
                            bytes,
                            sha256: x.sha256.clone(),
                        });
                    }
                    (Err(e), _) if e.status == Status::Cancelled => self.jobs[k].state = JobState::Cancelled,
                    (Err(e), _) => self.jobs[k].state = JobState::Failed { why: e.message.clone() },
                    _ => {
                        self.jobs[k].state = JobState::Failed {
                            why: String::from("No bytes came back"),
                        }
                    }
                }
            }
            Pending::Close(path) => {
                if is_ok(&a.terminal).is_ok() {
                    self.forget_root(&path);
                    self.say(String::from("Closed"));
                    self.memories_changed();
                }
            }
        }
    }

    /// A root opened, or not: kept and chosen (its deep link's node where it came with one), then the phone's other
    /// memory beside it, `mate`, opened after it; one opened `beside` is kept as it is, and not chosen.
    fn opened(&mut self, t: &Terminal, label: String, started: f64, beside: bool, mate: Option<String>) {
        match is_ok(t) {
            Ok(Body::Node(r)) if beside => {
                let path = r.path.clone();
                if !self.roots.iter().any(|x| x == &path) {
                    self.roots.push(path.clone());
                    self.nodes.insert(path.clone(), NodeState::new((**r).clone()));
                    self.say(format!("Opened {} beside it", r.name));
                    self.memories_changed();
                    self.rows_dirty = true;
                }
            }
            Ok(Body::Node(r)) => {
                let path = r.path.clone();
                if self.roots.iter().any(|x| x == &path) {
                    self.say(format!("{label} is already open"));
                } else {
                    self.roots.push(path.clone());
                    self.nodes.insert(path.clone(), NodeState::new((**r).clone()));
                    self.measuring.insert(path.clone(), started);
                    self.say(format!("Opened {}", r.name));
                    self.memories_changed();
                }
                if let Some(m) = mate {
                    self.open_beside(&m);
                }
                let link = self
                    .deep
                    .iter()
                    .position(|d| d.file == label)
                    .map(|k| self.deep.remove(k));
                self.expanded.insert(path.clone());
                self.ensure_children(&path);
                self.ensure_die(&path);
                match link.and_then(|l| l.target(&path)) {
                    Some(target) => self.go_to(&path, &target),
                    None => self.select(Sel::Node(path)),
                }
                self.rows_dirty = true;
            }
            Ok(_) => {}
            // a memory beside that does not open is no more than not there
            Err(_) if beside => {}
            Err(e) => {
                self.deep.retain(|d| d.file != label);
                self.say(format!("Cannot open {label}: {}", e.message));
            }
        }
    }

    /// Selects the node `target` under the root `root` once it is known: its ancestors expanded and listed by path, all
    /// at once (a path resolves without its parent listed first), and the node interpreted.
    pub fn go_to(&mut self, root: &str, target: &str) {
        for a in ancestors(root, target) {
            self.expanded.insert(a.clone());
            if !self.nodes.contains_key(&a) {
                self.nodes.insert(a.clone(), NodeState::placeholder(&a));
            }
            self.ensure_children(&a);
            self.ensure_info(&a);
        }
        if !self.nodes.contains_key(target) {
            self.nodes.insert(target.to_owned(), NodeState::placeholder(target));
        }
        self.ensure_info(target);
        self.pending_select = Some(target.to_owned());
        self.rows_dirty = true;
    }
}
