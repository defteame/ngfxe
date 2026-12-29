// SPDX-License-Identifier: MPL-2.0

//! The phone's contacts, calendar and notes made the same as the ones the operator's Sync service keeps, with the
//! computer at the phone in the place of the network ([`ngfxe_pc::sync`]): over a cable, infrared or Bluetooth, the
//! computer beginning ([`Syncs`]).
//!
//! The service is the running phone's network's, and the computer only borrows it. It asks for a copy with one exchange
//! and has it with the next ([`Syncs::lent`]); what became of the copy goes back once the phone is done
//! ([`SyncTurn::back`]). So the phone finds the same entries here whichever way it synchronises, and the list a person
//! sees is one. Meanwhile nothing else is put into the service ([`SyncTurn::out`]).
//!
//! A phone without a hardware version synchronises only once it has one and has started again. The person agrees to that
//! first ([`PcSyncStage::NeedsRestart`]); then the computer gives it one ([`ngfxe_pc::sync::version`]) and the phone
//! switches itself off. A page switches it on and asks for the synchronisation again.
//!
//! The phone's own Sync program, over the network, needs the version just the same \[C:run: the 5140's 3.17, the 3220's
//! 06.22, the 6020's 05.22, the 6230's 05.50\]. So before such a phone gets its Sync settings the computer asks for the
//! version, and gives it one in the same way ([`Syncs::ask`] with `air`); the settings themselves are the page's to ask
//! for ([`PcSyncStage::Ready`]).

use std::time::Duration;

use ngfxe_content::JobOptions;
use ngfxe_pc::job::{Ask, Job, JobError, Outcome};
use ngfxe_pc::sync::Synced;
use ngfxe_pc::sync::version::{ASSUMED, Given};
use ngfxe_pc::virtual_pc::RESTORED;
use ngfxe_pc::{Error, JobId, Transport, Trouble, Update};
use ngfxe_syncml::{Names, Service};

use super::Via;
use super::cable::SyncTurn;
use super::flow::PcPort;
use super::module::via;
use crate::personal::words::RESTORED as WENT_BACK;
use crate::sync::{PcSync, PcSyncStage, enter, words};

/// How long a job looks for the phone, of the phone's own time: it may still be starting.
const LOOKS: Duration = Duration::from_secs(60);

/// The service's stores by their addresses, the notes' last: not every phone synchronises those.
const STORES: [&str; 3] = ["contacts", "calendar", "notes"];

/// Where a synchronisation is.
#[derive(Debug, Default)]
enum At {
    /// Nobody asked for one.
    #[default]
    Rest,
    /// The service is asked for, once the link is free.
    Asked,
    /// It is here.
    Lent(Box<Service>),
    /// The phone is at it; the service as it stands, with what the phone has said so far.
    Runs(JobId, Box<Service>),
    /// The phone is to say whether it has a hardware version.
    Looks,
    /// It was asked, over this link.
    Asks(Transport, JobId),
    /// The phone is to get a hardware version.
    Gives,
    /// It gets one, over this link.
    Gets(Transport, JobId),
    /// It has one, and switches itself off.
    Off,
}

/// A link the phone synchronises over with a computer.
#[derive(Debug)]
struct Way {
    link: Transport,
    /// The stores it does.
    stores: Vec<String>,
    /// What the computer calls itself and its stores to this phone.
    names: Names,
    /// It needs a hardware version for it.
    versioned: bool,
}

/// The synchronisations a person asked for (module head).
#[derive(Debug, Default)]
pub struct Syncs {
    /// The links the phone synchronises over with a computer; none: it does not.
    ways: Vec<Way>,
    /// The one of them the last was asked for over, and whether the person chose it.
    way: usize,
    chosen: Option<Via>,
    /// The hardware version of its board, where one is known.
    version: Option<&'static str>,
    /// What was asked for last is for the phone's own Sync program.
    air: bool,
    at: At,
    /// Work began since [`Syncs::take_begun`].
    begun: bool,
    /// The job under way has seen the phone on its cable, and the phone is off it now ([`Syncs::sees`]).
    met: bool,
    gone: bool,
    back: Option<Vec<u8>>,
    view: PcSync,
    moved: bool,
}

impl Syncs {
    /// These over `link` too, of the `notes` too, of a phone that goes by the `names` the computer begins with there. The
    /// first link is the one used where the person chooses none.
    #[must_use]
    pub fn over(mut self, link: Transport, notes: bool, names: Names) -> Syncs {
        let stores = STORES[..if notes { 3 } else { 2 }].iter();
        self.ways.push(Way {
            link,
            stores: stores.map(|s| (*s).to_owned()).collect(),
            names,
            versioned: true,
        });
        self
    }

    /// These, the phone synchronising over the link added last without a hardware version too.
    #[must_use]
    pub fn unversioned(mut self) -> Syncs {
        if let Some(w) = self.ways.last_mut() {
            w.versioned = false;
        }
        self
    }

    /// These, for a phone whose board has the hardware `version`; `None`: it is not known, and [`ASSUMED`] serves.
    #[must_use]
    pub fn of_board(self, version: Option<&'static str>) -> Syncs {
        Syncs { version, ..self }
    }

    /// The link of the one asked for last, or the first; none where the phone synchronises over none.
    #[must_use]
    pub fn link(&self) -> Option<Transport> {
        self.ways.get(self.way).map(|w| w.link)
    }

    /// Synchronises the phone. One at a time: another request while it waits or runs changes nothing. `restart`: the
    /// person agreed to the restart that [`PcSyncStage::NeedsRestart`] is about, and that comes first. `air`: the phone's
    /// own program is to synchronise, and the computer only makes the phone ready for it. `over`: the link the person
    /// chose.
    pub fn ask(&mut self, restart: bool, air: bool, over: Option<Via>) {
        if self.busy() {
            return;
        }
        (self.air, self.chosen) = (air, over);
        let way = self.ways.iter().position(|w| over.is_none_or(|o| o == via(w.link)));
        self.way = way.unwrap_or_default();
        if way.is_none() && !air {
            return self.says(PcSyncStage::Failed, Some(words::NO_LINK));
        }
        self.at = match (restart, air) {
            (true, _) => At::Gives,
            (false, true) => At::Looks,
            (false, false) => At::Asked,
        };
        self.begun = true;
        self.says(PcSyncStage::Waiting, None);
    }

    /// The person stopped it: the job to stop, where one runs.
    pub fn stop(&mut self) -> Option<(Transport, JobId)> {
        match &self.at {
            At::Rest => None,
            At::Asked | At::Lent(_) | At::Looks | At::Gives | At::Off => {
                self.at = At::Rest;
                self.says(PcSyncStage::Failed, Some(words::STOPPED));
                None
            }
            At::Runs(id, _) => Some((self.link()?, *id)),
            At::Gets(on, id) | At::Asks(on, id) => Some((*on, *id)),
        }
    }

    /// Whether one waits or is under way.
    #[must_use]
    pub const fn busy(&self) -> bool {
        !matches!(self.at, At::Rest | At::Off)
    }

    /// Whether work began since the last call.
    pub fn take_begun(&mut self) -> bool {
        core::mem::take(&mut self.begun)
    }

    /// What the running phone has to do with its service after this exchange. `free`: nothing else is on the link, so a
    /// copy taken now is not old when the phone comes to it.
    pub fn turn(&mut self, free: bool) -> SyncTurn {
        SyncTurn {
            asks: free && matches!(self.at, At::Asked),
            out: matches!(self.at, At::Lent(_) | At::Runs(..)),
            back: self.back.take(),
        }
    }

    /// The copy asked for, in its octets ([`Service::octets`]); none in `octets`: the phone's network has no such service.
    pub fn lent(&mut self, octets: &[u8]) {
        if !matches!(self.at, At::Asked) {
            return;
        }
        if let Some(s) = Service::of_octets(octets) {
            self.at = At::Lent(Box::new(s));
        } else {
            self.at = At::Rest;
            self.says(PcSyncStage::Failed, Some(words::NO_SERVICE));
        }
    }

    /// Whether the phone is on the link's cable, as the link's engine has it; `None`: it does not say.
    pub fn sees(&mut self, on: Option<bool>) {
        self.met |= on == Some(true);
        self.gone = on == Some(false);
    }

    /// Begins once the service is here, or gives the phone its version; returns the job it queued.
    pub fn pump(&mut self, port: &mut dyn PcPort) -> Option<(Transport, JobId)> {
        let job = match &self.at {
            At::Lent(service) => {
                let way = self.ways.get(self.way)?;
                Job::Sync {
                    on: way.link,
                    service: service.clone(),
                    stores: way.stores.clone(),
                    names: Box::new(way.names),
                    versioned: way.versioned,
                    obex_max: JobOptions::default().obex_max,
                    timeout: LOOKS,
                }
            }
            At::Looks => self.on_its_cable(Job::HasVersion),
            At::Gives => self.on_its_cable(Job::GiveVersion(self.version.unwrap_or(ASSUMED).to_owned())),
            _ => return None,
        };
        let on = job.transport();
        match port.run(job) {
            Ok(id) => {
                self.at = match core::mem::take(&mut self.at) {
                    At::Lent(service) => At::Runs(id, service),
                    At::Looks => At::Asks(on, id),
                    _ => At::Gets(on, id),
                };
                (self.met, self.gone) = (false, false);
                Some((on, id))
            }
            // no such link, the one thing a port refuses these jobs for
            Err(_) => {
                self.at = At::Rest;
                self.says(PcSyncStage::Failed, Some(words::NO_LINK));
                None
            }
        }
    }

    /// A job at the phone's version service: a phone on the USB cable has it there, any other on the FBUS cable.
    fn on_its_cable(&self, job: Job) -> Job {
        if self.ways.iter().any(|w| w.link == Transport::Usb) {
            Job::OnUsb {
                job: Box::new(job),
                timeout: LOOKS,
            }
        } else {
            job
        }
    }

    /// The phone went back to a snapshot, and its network with it: nothing goes back. A job under way is stopped and says so
    /// itself.
    pub fn restored(&mut self) {
        self.back = None;
        if matches!(self.at, At::Asked | At::Lent(_) | At::Looks | At::Gives | At::Off) {
            self.at = At::Rest;
            self.says(PcSyncStage::Failed, Some(WENT_BACK));
        }
    }

    /// A job's update from the virtual PC on `link` (the others' are not these).
    pub fn update(&mut self, link: Transport, u: &Update) {
        let (on, own, stage) = match &self.at {
            At::Runs(id, _) => (self.link(), *id, PcSyncStage::Running),
            At::Asks(on, id) => (Some(*on), *id, PcSyncStage::Running),
            At::Gets(on, id) => (Some(*on), *id, PcSyncStage::Restarting),
            _ => return,
        };
        if on != Some(link) {
            return;
        }
        match u {
            Update::Service { id, service } if *id == own => {
                // it is there, whatever its link says of that
                self.met = true;
                if let At::Runs(_, now) = &mut self.at {
                    now.clone_from(&service.0);
                }
            }
            Update::Note { id, text } if *id == own && text.starts_with("waiting") => {
                self.says(PcSyncStage::Waiting, Some(words::TOOL));
            }
            // over Bluetooth the phone asks its person before it lets the computer in
            Update::Asks { id, what: Some(what) } if *id == own => match what {
                Ask::Accept => self.says(PcSyncStage::Waiting, Some(words::ACCEPT)),
                Ask::Code(code) => self.says(PcSyncStage::Waiting, Some(&enter(code))),
            },
            Update::Started { id, .. } | Update::Note { id, .. } | Update::Asks { id, what: None } if *id == own => {
                self.says(stage, None);
            }
            Update::Finished { id, result } if *id == own => match core::mem::take(&mut self.at) {
                At::Runs(_, now) => self.finished(now, result),
                At::Asks(..) => self.looked(result),
                _ => self.given(result),
            },
            _ => {}
        }
    }

    /// The phone said whether it has a version, or nothing.
    fn looked(&mut self, result: &Result<Outcome, JobError>) {
        let why = match result {
            Ok(Outcome::HasVersion(true)) => return self.says(PcSyncStage::Ready, None),
            Ok(Outcome::HasVersion(false)) => return self.says(PcSyncStage::NeedsRestart, Some(words::RESTART)),
            Err(JobError::Stopped(why)) if why == RESTORED => WENT_BACK,
            Err(JobError::Stopped(_)) => words::STOPPED,
            _ => words::SILENT,
        };
        self.says(PcSyncStage::Failed, Some(why));
    }

    /// The phone has its version now, or did not take it.
    fn given(&mut self, result: &Result<Outcome, JobError>) {
        let why = match result {
            Ok(Outcome::Version(Given::GoesOff)) => {
                self.at = At::Off;
                return self.says(PcSyncStage::Restarting, None);
            }
            Ok(Outcome::Version(Given::Has)) if self.air => return self.says(PcSyncStage::Ready, None),
            // it had one: an answer went missing before
            Ok(Outcome::Version(Given::Has)) => words::READY,
            Err(JobError::Stopped(why)) if why == RESTORED => WENT_BACK,
            Err(JobError::Stopped(_)) => words::STOPPED,
            _ => words::NO_RESTART,
        };
        self.says(PcSyncStage::Failed, Some(why));
    }

    /// The job ended; `now`: the service as the phone's last message left it.
    fn finished(&mut self, mut now: Box<Service>, result: &Result<Outcome, JobError>) {
        let why = match result {
            Ok(Outcome::Synced(Synced::Done(s))) => {
                self.back = Some(s.octets());
                return self.says(PcSyncStage::Done, None);
            }
            // nothing was begun
            Ok(Outcome::Synced(Synced::NoVersion)) => {
                return self.says(PcSyncStage::NeedsRestart, Some(words::RESTART));
            }
            Ok(Outcome::Synced(Synced::NotNow)) => return self.says(PcSyncStage::Failed, Some(words::NOT_NOW)),
            Err(JobError::Stopped(why)) if why == RESTORED => {
                return self.says(PcSyncStage::Failed, Some(WENT_BACK));
            }
            Err(JobError::Irda(Error::NotFound(_))) => return self.says(PcSyncStage::Failed, Some(words::NOT_FOUND)),
            Err(JobError::Link(Error::Timeout(_))) if !self.met => {
                return self.says(PcSyncStage::Failed, Some(words::SILENT));
            }
            // it was not let in, and nothing was begun
            Err(JobError::Link(Error::Bluetooth(t))) => {
                let why = match t {
                    Trouble::NotFound | Trouble::NotTaken => words::NOT_ON_AIR,
                    Trouble::NotAccepted | Trouble::NotPaired => words::NOT_ACCEPTED,
                    Trouble::WrongCode => words::WRONG_CODE,
                    Trouble::NoService => words::NO_LINK,
                };
                return self.says(PcSyncStage::Failed, Some(why));
            }
            Err(JobError::Stopped(_)) => words::STOPPED,
            Err(JobError::Link(_)) if self.gone => words::CABLE_OUT,
            _ => words::ENDED,
        };
        // what the phone has said holds: it doesn't say it again. What was on its way to it may be there
        now.left();
        self.back = Some(now.octets());
        self.says(PcSyncStage::Failed, Some(why));
    }

    fn says(&mut self, stage: PcSyncStage, why: Option<&str>) {
        let v = PcSync {
            stage,
            why: why.map(str::to_owned),
            air: self.air,
            over: self.chosen,
        };
        if v != self.view {
            (self.view, self.moved) = (v, true);
        }
    }

    /// How it goes, when that changed since the last call.
    pub fn view_changed(&mut self) -> Option<PcSync> {
        core::mem::take(&mut self.moved).then(|| self.view.clone())
    }
}

#[cfg(test)]
mod tests;
