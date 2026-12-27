// SPDX-License-Identifier: MPL-2.0

//! The internet and the relay through the host: the gateway's requests and the relay's asks to the host, their answers
//! to the session at a slice's top, and for the built-in sounds through the host (`super::sounds`), whether a missing
//! sound was reported.

use ngfxe_app_proto::status::InternetView;
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::payload::{NetAnswer, NetFailure, NetOutcome, NetRequest, RelayAnswer, RelayAsk, RelayFailure};
use ngfxe_emu_session::Session;

use super::host::Host;

/// What the phone's network has through the host.
pub(super) struct NetDue {
    /// The internet through this computer: what the host has fetched, while the phone has it.
    internet: Option<InternetView>,
    /// Answers given at the next slice's top (a host that could not fetch answers at once).
    internet_due: Vec<NetAnswer>,
    /// The relay's answers given at the next slice's top (a host without a relay).
    relay_due: Vec<RelayAnswer>,
    /// A built-in sound the host could not give has been said: once a phone.
    sounds_said: bool,
}

impl NetDue {
    /// The phone's network through the host: `internet`, what it has fetched while the phone has the internet through
    /// this computer (none: it has not).
    pub(super) fn new(internet: Option<InternetView>) -> NetDue {
        NetDue {
            internet,
            internet_due: Vec::new(),
            relay_due: Vec::new(),
            sounds_said: false,
        }
    }

    /// What the host has fetched, while the phone has the internet through this computer (the status says it).
    pub(super) fn internet(&self) -> Option<&InternetView> {
        self.internet.as_ref()
    }

    /// Another run of the phone: what was asked before is answered no more ([`Host::network_flush`]). A phone gone back to
    /// a snapshot asks again for what that waits for.
    pub(super) fn flush<H: Host>(&mut self, h: &mut H) {
        self.internet_due.clear();
        self.relay_due.clear();
        h.network_flush();
    }

    /// The connections the phone has open in the snapshot that `s` goes on from: the host has none of them, which the
    /// phone is told at the next slice's top. It would wait for each until its idle limit.
    pub(super) fn links_gone(&mut self, s: &Session) {
        let gone = s.relay_links().into_iter().map(|id| RelayAnswer::Failed {
            id,
            why: RelayFailure::Gone,
            detail: String::from("open when the snapshot was saved"),
        });
        self.relay_due.extend(gone);
    }

    /// The internet port's request, to the host; a host that cannot fetch it has it answered at the next slice's top
    /// with its reason.
    pub(super) fn internet_ask<H: Host>(&mut self, h: &mut H, r: NetRequest) {
        let Some(v) = self.internet.as_mut() else { return };
        v.requests += 1;
        let id = r.id;
        if let Err(why) = h.internet(r) {
            self.internet_refused(id, why);
        }
    }

    /// A request the host cannot fetch: answered at the next slice's top with the reason.
    fn internet_refused(&mut self, id: u32, why: String) {
        self.internet_due.push(NetAnswer {
            id,
            outcome: NetOutcome::Failed {
                why: NetFailure::Off,
                detail: why,
            },
        });
    }

    /// The relay's ask, to the host; a host without a relay has the link failed at the next slice's top with its reason
    /// (an ask on an already failed link needs none).
    pub(super) fn relay_ask<H: Host>(&mut self, h: &mut H, a: RelayAsk) {
        let id = a.id();
        let opens = matches!(a, RelayAsk::Open { .. } | RelayAsk::Datagram { .. });
        if let Err(why) = h.relay(a)
            && opens
            && !self.relay_due.iter().any(|d| d.id() == id)
        {
            self.relay_due.push(RelayAnswer::Failed {
                id,
                why: RelayFailure::Off,
                detail: why,
            });
        }
    }

    /// The relay's answers since the last slice, to the session `s` (at the top of this one's first step).
    pub(super) fn feed_relay<H: Host>(&mut self, h: &mut H, s: &mut Session) {
        let mut answers = core::mem::take(&mut self.relay_due);
        h.relay_answers(&mut answers);
        for a in answers {
            s.command(Command::RelayAnswer(Box::new(a)));
        }
    }

    /// The internet's answers since the last slice, to the session `s` (at the top of this one's first step).
    pub(super) fn feed_internet<H: Host>(&mut self, h: &mut H, s: &mut Session) {
        let Some(v) = self.internet.as_mut() else { return };
        let mut answers = core::mem::take(&mut self.internet_due);
        h.internet_answers(&mut answers);
        for a in answers {
            v.answered += 1;
            match &a.outcome {
                // a page that came ends what the last failure said: the status says what is wrong now
                NetOutcome::Page { body, .. } => {
                    v.octets += body.len() as u64;
                    v.last_error = None;
                }
                NetOutcome::Failed { detail, .. } => v.last_error = Some(detail.clone()),
                NetOutcome::Resolved | NetOutcome::Address { .. } => {}
            }
            s.command(Command::InternetAnswer(Box::new(a)));
        }
    }

    /// Whether a built-in sound the host could not give is still to be said: yes once a phone, the first time.
    pub(super) fn first_silence(&mut self) -> bool {
        !core::mem::replace(&mut self.sounds_said, true)
    }
}
