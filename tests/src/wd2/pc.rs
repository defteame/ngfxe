// SPDX-License-Identifier: MPL-2.0

//! A computer in front of a WD2 phone's infrared, as the apps have one: their install flow over the virtual PC
//! (`docs/architecture/apps.md#content-install`), on the phone's own time ([`Phone::meets`]).
//!
//! [`Phone::meets`]: super::phone::Phone::meets

use std::time::Duration;

use ngfxe_app_model::content::flow::{CANCELLED, Flow, FlowOptions, PcPort};
use ngfxe_app_model::content::{ContentFile, ItemView};
use ngfxe_catalogue::content_caps;
use ngfxe_emu_session::Session;
use ngfxe_hostlink::frontend::guest_of;
use ngfxe_pc::irda::lap::SNRM;
use ngfxe_pc::job::JobError;
use ngfxe_pc::{Arrival, Job, JobId, Outcome, Pc, Transport, Update};

/// The virtual PC as the flow asks it.
struct Port<'a>(&'a mut Pc);

impl PcPort for Port<'_> {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        self.0.push(job).map_err(|j| format!("no link for {}", j.what()))
    }

    fn stop(&mut self, _: Transport, id: JobId) {
        self.0.stop(id, CANCELLED);
    }
}

/// How a frame begins that asks for a connection: its flag, the address of everyone, SNRM with the poll bit.
const ASKS: [u8; 3] = [0xC0, 0xFF, SNRM | 0x10];

/// The computer.
pub struct Computer {
    pc: Pc,
    flow: Flow,
    /// How each job ended.
    pub ended: Vec<Result<Outcome, JobError>>,
    /// The files the phone sent by itself, and those that broke off.
    pub came: Vec<Arrival>,
    /// What the flow and the jobs said, in order.
    pub said: Vec<String>,
    /// When the phone asked for a connection of its own, on its time.
    pub asked: Vec<Duration>,
    /// When it said something itself.
    pub spoke: Vec<Duration>,
    /// The last bytes heard: a frame comes in pieces.
    tail: Vec<u8>,
}

impl Computer {
    /// A computer with infrared in front of `s`'s phone.
    #[must_use]
    pub fn with_infrared(s: &Session) -> Computer {
        let caps = s.image_identity().and_then(|id| content_caps(&id.product, &id.version));
        let opts = FlowOptions {
            links: vec![ngfxe_desc::content::Transport::Irda],
            ..FlowOptions::default()
        };
        Computer {
            pc: Pc::new(Transport::Irda, guest_of(s), ngfxe_pc::virtual_pc::SEED),
            flow: Flow::with(caps, opts),
            ended: Vec::new(),
            came: Vec::new(),
            said: Vec::new(),
            asked: Vec::new(),
            spoke: Vec::new(),
            tail: Vec::new(),
        }
    }

    /// Whether it is there for the phone while it has nothing to do ([`Pc::listen`]).
    pub fn listen(&mut self, on: bool) {
        self.pc.listen(on);
    }

    /// *Install content...* with `file`: its item.
    ///
    /// # Panics
    ///
    /// One file makes no item.
    pub fn install(&mut self, file: ContentFile) -> u32 {
        self.flow.add(vec![file])[0]
    }

    /// The item as the app shows it.
    #[must_use]
    pub fn item(&self, id: u32) -> Option<ItemView> {
        self.flow.view().items.into_iter().find(|i| i.id == id)
    }

    /// Whether the item came to its end, installed or refused.
    #[must_use]
    pub fn done(&self, id: u32) -> bool {
        self.item(id).is_none_or(|i| i.stage.ended())
    }

    /// Queues `job` beside the flow's.
    ///
    /// # Panics
    ///
    /// The job is another link's.
    pub fn job(&mut self, job: Job) {
        let what = job.what();
        assert!(self.pc.push(job).is_ok(), "no link for {what}");
    }

    /// Whether no job runs or waits.
    #[must_use]
    pub fn idle(&self) -> bool {
        !self.pc.busy()
    }

    /// The phone's bytes up to `now`: the computer's.
    pub(super) fn meet(&mut self, now: Duration, heard: &[u8]) -> Vec<u8> {
        if !heard.is_empty() {
            self.tail.extend_from_slice(heard);
            if self.tail.windows(ASKS.len()).any(|w| w == ASKS) {
                self.asked.push(now);
            }
            self.tail.drain(..self.tail.len().saturating_sub(ASKS.len() - 1));
            self.pc.input(now, heard);
        }
        self.flow.pump(&mut Port(&mut self.pc), now);
        let bytes = self.pc.output(now);
        if !bytes.is_empty() {
            self.spoke.push(now);
        }
        let mut ups = Vec::new();
        self.pc.drain(&mut ups);
        for u in ups {
            self.flow.update(Transport::Irda, &u);
            match u {
                Update::Note { text, .. } => self.said.push(text),
                Update::Finished { result, .. } => self.ended.push(result),
                Update::Arrival(a) => {
                    self.said.push(a.to_string());
                    if !matches!(a, Arrival::Coming { .. }) {
                        self.came.push(a);
                    }
                }
                _ => {}
            }
        }
        self.said.extend(self.flow.take_lines());
        bytes
    }
}
