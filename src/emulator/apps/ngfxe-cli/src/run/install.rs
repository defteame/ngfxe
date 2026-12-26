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
//! - Without `--steps` the run ends once the flash has been quiet for a few seconds of guest time after the last item
//!   ended, so `--nor-out`'s image holds each file whole: the phone answers before its flash does. A phone that writes on
//!   is stopped after a minute, and a line says so.
//! - `--install-into FOLDER` puts the files into that folder of the phone's Gallery, as Phone content's *Add files…* does:
//!   any file goes there, and the phone says what it does not open.
//! - Exit 1 when an item was refused (by ngfxe or the phone), 4 when the run ended with items not done.

use std::borrow::Cow;
use std::time::Duration;

use ngfxe_app_model::content::ContentFile;
use ngfxe_app_model::content::flow::{CANCELLED, Flow, FlowOptions, PcPort};
use ngfxe_app_model::files::FolderHeld;
use ngfxe_emu_proto::common::LinkId;
use ngfxe_emu_session::Session;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_hostlink::virtual_pc::{Job, JobId, Transport, Update};
use ngfxe_hostlink::{FarEnd, Links, TcpEndpoint};

use crate::exit;

/// The largest file `--install` reads, bytes: well over the largest the builds take.
pub(crate) const READ_MAX: u64 = 8 << 20;

/// How long the flash has been quiet when the run ends, once the last item ended (with no `--steps`).
const QUIET: Duration = Duration::from_secs(4);
/// The longest the run waits for that.
const SETTLE_MAX: Duration = Duration::from_secs(60);
/// How often the flash is looked at meanwhile.
const LOOK: Duration = Duration::from_millis(250);

/// The steps `d` of guest time takes.
fn steps_of(s: &Session, d: Duration) -> u64 {
    s.machine_hz().saturating_mul(u64::try_from(d.as_millis()).unwrap_or(0)) / 1_000
}

/// The phone's flash after the last item, watched until it is quiet: at steps of the guest's own time, so a run ends at
/// the same step whatever its slices.
struct Settling {
    /// The step the queue was done at.
    from: u64,
    /// The flash as last seen, each medium.
    seen: Vec<Vec<u8>>,
    /// The step it was last seen to change at.
    changed: u64,
    /// The step it is looked at next.
    look: u64,
    /// The step the run ends at, once known.
    end: Option<u64>,
}

impl Settling {
    fn new(s: &Session) -> Settling {
        let now = s.steps();
        Settling {
            from: now,
            seen: flash(s).into_iter().map(Cow::into_owned).collect(),
            changed: now,
            look: now.saturating_add(steps_of(s, LOOK)),
            end: None,
        }
    }

    /// Looks at the flash where it is time to; whether the phone was still writing when the wait was given up.
    fn look(&mut self, s: &Session) -> bool {
        let now = s.steps();
        if self.end.is_some() || now < self.look {
            return false;
        }
        self.look = now.saturating_add(steps_of(s, LOOK));
        let now_holds = flash(s);
        if *now_holds != *self.seen {
            self.seen = now_holds.into_iter().map(Cow::into_owned).collect();
            self.changed = now;
        }
        let quiet = now - self.changed >= steps_of(s, QUIET);
        let late = now - self.from >= steps_of(s, SETTLE_MAX);
        if quiet || late {
            self.end = Some(now);
        }
        late && !quiet
    }
}

/// The phone's flash as it is: each medium its node has, the 6230's NAND beside its NOR.
fn flash(s: &Session) -> Vec<Cow<'_, [u8]>> {
    s.media().into_iter().filter_map(|(_, m)| m.whole().ok()).collect()
}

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

    fn stop(&mut self, link: Transport, id: JobId) {
        self.links.stop_job(link, id, CANCELLED);
    }
}

/// The folder `--install-into` names, by its names from the top (`Gallery/Music files`, `predefgallery/predefmusic`): each
/// a predefined folder's menu name or the phone's own name.
///
/// # Errors
/// A folder of the memory card, which takes files with the phone off (`ngfxe card add`), never over the cable.
pub(crate) fn folder(names: &str) -> Result<FolderHeld, String> {
    let parts: Vec<&str> = names.split(['/', '\\']).filter(|n| !n.is_empty()).collect();
    if parts
        .first()
        .is_some_and(|p| p.eq_ignore_ascii_case(ngfxe_app_files::places::CARD))
    {
        return Err(String::from(
            "--install-into: the memory card takes files while the phone is off: put them on its file with ngfxe card add",
        ));
    }
    let path: Vec<String> = parts
        .iter()
        .map(|n| ngfxe_app_files::places::alias_of(n).to_owned())
        .collect();
    let words = path
        .iter()
        .map(|n| ngfxe_app_files::places::shown(n))
        .collect::<Vec<_>>()
        .join(" › ");
    Ok(FolderHeld {
        id: None,
        path,
        words,
        card: false,
    })
}

/// `--install`'s part of a run.
pub(crate) struct Installing {
    flow: Flow,
    /// The files, queued when the run reaches `at`.
    pending: Option<Vec<ContentFile>>,
    /// The folder they go into (`--install-into`).
    into: Option<FolderHeld>,
    at: u64,
    /// No `--steps`: the run ends once the queue is done.
    until_done: bool,
    /// The queue is done, and the flash is watched until it is quiet.
    settling: Option<Box<Settling>>,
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
        into: Option<FolderHeld>,
        until_done: bool,
    ) -> Installing {
        let caps = s
            .image_identity()
            .and_then(|id| ngfxe_catalogue::content_caps(&id.product, &id.version));
        let mut links = vec![ngfxe_desc::content::Transport::Fbus];
        if s.link_available(LinkId::IR) {
            links.push(ngfxe_desc::content::Transport::Irda);
        }
        if s.link_available(LinkId::BT) {
            links.push(ngfxe_desc::content::Transport::Bluetooth);
        }
        if let Some(over) = prefer.filter(|_| caps.is_some_and(ngfxe_desc::content::ContentCaps::in_order)) {
            // its links go in order, nobody asked; a command names one
            links.retain(|l| *l == over);
        }
        let opts = FlowOptions {
            links,
            prefer,
            ..FlowOptions::default()
        };
        Installing {
            flow: Flow::with(caps, opts),
            pending: Some(files),
            into,
            at: at.unwrap_or(0),
            until_done,
            settling: None,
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
            let _ = self.flow.add_into(files, self.into.as_ref());
        }
        self.ups.clear();
        for link in [LinkId::FBUS, LinkId::IR, LinkId::BT] {
            links.updates_of(link, &mut self.ups);
        }
        for (link, u) in &self.ups {
            let t = match *link {
                LinkId::FBUS => Transport::Fbus,
                LinkId::BT => Transport::Bluetooth,
                _ => Transport::Irda,
            };
            self.flow.update(t, u);
        }
        let now = guest_of(s);
        self.flow.pump(
            &mut Port {
                s: &mut *s,
                links: &mut *links,
                lines: &mut lines,
            },
            now,
        );
        lines.extend(self.flow.take_lines());
        let steps = s.steps();
        out.extend(lines.into_iter().map(|l| format!("install   step {steps} {l}")));
        if !self.until_done || self.pending.is_some() || self.flow.busy() {
            self.settling = None;
        } else if self.settling.get_or_insert_with(|| Box::new(Settling::new(s))).look(s) {
            out.push(format!(
                "install   step {steps} the phone was still writing its flash {} s after the last file",
                SETTLE_MAX.as_secs()
            ));
        }
    }

    /// Whether the run may end here: with no `--steps`, the queue done and the flash settled.
    pub(crate) fn finished(&self) -> bool {
        self.settling.as_ref().is_some_and(|q| q.end.is_some())
    }

    /// Whether items are still to be sent (the virtual PC wants its 1 ms slices while they are).
    pub(crate) fn busy(&self) -> bool {
        self.flow.busy()
    }

    /// The step this part of the run has something to do at next: the files queued, while the run is before it; the
    /// flash looked at.
    pub(crate) fn due(&self, steps: u64) -> Option<u64> {
        let at = match &self.settling {
            Some(q) => Some(q.look),
            None => self.pending.as_ref().map(|_| self.at),
        };
        at.filter(|at| *at > steps)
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_goes_by_its_menu_names_and_the_card_is_none_of_them() {
        let f = super::folder("Gallery/Music files").unwrap();
        assert_eq!(f.path, ["predefgallery", "predefmusic"]);
        assert_eq!(f.words, "Gallery › Music files");
        let f = super::folder(r"predefgallery\predefgraphics").unwrap();
        assert_eq!(f.words, "Gallery › Graphics");
        let why = super::folder("memory card/Music files").unwrap_err();
        assert!(why.contains("ngfxe card add"), "{why}");
    }
}
