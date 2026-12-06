// SPDX-License-Identifier: MPL-2.0

//! `ngfxe run --install FILE…` (`docs/architecture/apps.md#content-install`): content installed as over a cable, by the
//! virtual PC on the phone's own link, the phone's firmware receiving, checking and filing it. The flow is the desktop's
//! and the web's (`ngfxe_app_model::content::flow`): each file checked against the build's content caps
//! (`ngfxe_catalogue::content_caps`), the build's first route for the kind (`--install-over` prefers a link), the items
//! one at a time as jobs on the virtual PC (`ngfxe_hostlink::virtual_pc`), the link opened if the run was not started
//! with it (a logged command, so a replay opens it at the same step).
//!
//! - The files are queued when the run starts, or at `--install-at STEP`; an item over the cable first asks the phone
//!   who it is, so one queued at power-on waits for the phone to come up.
//! - Each step is a line (`install   step N 1 NgTest: 40 % (560 of 1391 bytes)`), printed even with `--quiet`.
//! - Without `--steps` the run ends a second of guest time after the last item ended.
//! - Exit 1 when an item was refused (by ngfxe or the phone), 4 when the run ended with items not done.

use std::time::Duration;

use ngfxe_app_model::content::ContentFile;
use ngfxe_app_model::content::flow::{Flow, FlowOptions, PcPort};
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_session::Session;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Transport, Update};
use ngfxe_hostlink::{FarEnd, Links, TcpEndpoint};

use crate::exit;

/// The largest file `--install` reads, bytes: well over the largest the builds take.
pub(crate) const READ_MAX: u64 = 8 << 20;

/// How long the run goes on once the last item ended (with no `--steps`): the phone's own writes settle \[S\].
const SETTLE: Duration = Duration::from_secs(1);

/// The virtual PC as the flow asks it: the run's host links and its session.
struct Port<'a> {
    s: &'a mut Session,
    links: &'a mut Links<FarEnd<TcpEndpoint>>,
    lines: &'a mut Vec<String>,
}

impl PcPort for Port<'_> {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        let t = job.transport();
        // the link's check, the queue and the link opened are every frontend's (`ngfxe_hostlink::virtual_pc::queue`)
        let (id, opened) = ngfxe_hostlink::virtual_pc::queue(self.s, self.links, job)?;
        if opened {
            self.lines
                .push(format!("the {} link opened for the virtual PC", t.name()));
        }
        Ok(id)
    }
}

/// `--install`'s part of a run.
pub(crate) struct Installing {
    flow: Flow,
    /// The files, queued when the run reaches `at`.
    pending: Option<Vec<ContentFile>>,
    at: u64,
    /// No `--steps`: the run ends once the queue is done.
    until_done: bool,
    /// The step the queue was last seen done at.
    idle_since: Option<u64>,
    ups: Vec<(LinkId, Update)>,
}

impl Installing {
    /// The install of `files` on the session `s` runs, queued at step `at` (the run's start when `None`), the route
    /// over `prefer` where the build offers one; `until_done`: the run ends when the queue does.
    pub(crate) fn new(
        s: &Session,
        files: Vec<ContentFile>,
        at: Option<u64>,
        prefer: Option<ngfxe_desc::content::Transport>,
        until_done: bool,
    ) -> Installing {
        let caps = s
            .image_identity()
            .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version));
        let mut links = vec![ngfxe_desc::content::Transport::Fbus];
        if s.link_available(LinkId::IR) {
            links.push(ngfxe_desc::content::Transport::Irda);
        }
        let opts = FlowOptions {
            links,
            prefer,
            ..FlowOptions::default()
        };
        Installing {
            flow: Flow::with(caps, opts),
            pending: Some(files),
            at: at.unwrap_or(0),
            until_done,
            idle_since: None,
            ups: Vec::new(),
        }
    }

    /// After a slice: the files queued once their step is reached, the virtual PC's updates to the flow, its next
    /// jobs; the lines to print (the step first).
    pub(crate) fn after_slice(
        &mut self,
        s: &mut Session,
        links: &mut Links<FarEnd<TcpEndpoint>>,
        out: &mut Vec<String>,
    ) {
        let mut lines = Vec::new();
        if s.steps() >= self.at
            && let Some(files) = self.pending.take()
        {
            let _ = self.flow.add(files);
        }
        self.ups.clear();
        links.updates(&mut self.ups);
        for (link, u) in &self.ups {
            let t = if *link == LinkId::FBUS {
                Transport::Fbus
            } else {
                Transport::Irda
            };
            self.flow.update(t, u);
        }
        self.flow.pump(&mut Port {
            s: &mut *s,
            links: &mut *links,
            lines: &mut lines,
        });
        lines.extend(self.flow.take_lines());
        let steps = s.steps();
        out.extend(lines.into_iter().map(|l| format!("install   step {steps} {l}")));
        if self.pending.is_none() && !self.flow.busy() {
            self.idle_since.get_or_insert(steps);
        } else {
            self.idle_since = None;
        }
    }

    /// Whether the run may end here: with no `--steps`, the queue done and a second of guest time since.
    pub(crate) fn finished(&self, s: &Session) -> bool {
        let settle = s
            .machine_hz()
            .saturating_mul(u64::try_from(SETTLE.as_millis()).unwrap_or(0))
            / 1_000;
        self.until_done && self.idle_since.is_some_and(|at| s.steps() >= at.saturating_add(settle))
    }

    /// Whether items are still to be sent (the virtual PC wants its 1 ms slices while they are).
    pub(crate) fn busy(&self) -> bool {
        self.flow.busy()
    }

    /// The step the files are queued at, while the run is before it.
    pub(crate) fn due(&self, steps: u64) -> Option<u64> {
        (self.pending.is_some() && self.at > steps).then_some(self.at)
    }

    /// The end: a summary line, and the exit it asks (0 all installed; 1 one refused; 4 some not done).
    pub(crate) fn summary(&self) -> (String, u8) {
        let (installed, refused) = self.flow.counts();
        let queued = self.flow.view().items.len();
        let open = queued.saturating_sub(installed + refused) + self.pending.as_ref().map_or(0, Vec::len);
        let mut line = format!("install   {installed} installed, {refused} refused");
        if open > 0 {
            line.push_str(&format!(", {open} not done when the run ended"));
        }
        let code = if refused > 0 {
            exit::FAILURE
        } else if open > 0 {
            exit::PARTIAL
        } else {
            exit::OK
        };
        (line, code)
    }
}
