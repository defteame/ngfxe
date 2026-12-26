// SPDX-License-Identifier: MPL-2.0

//! The network's commands and the host's answers. An SMS, a call, a hang-up or the operator's settings go into the
//! network's script, logged now and keyed by the pump's point. The rest (the internet port's and the relay's answers, a
//! message for the MMSC and its echo, a suite offered over the air, a push-to-talk frame, a built-in sound) is offered
//! to the nodes at this stop and logged only when one takes it. [`crate::internet`], [`crate::relay`], [`crate::mms`]
//! and [`crate::sounds`] convert them.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::surface::PhoneIo;
use ngfxe_emu_proto::api::{Command, Event, ReplayRecord};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::options::NetHost;
use ngfxe_emu_proto::payload::{Line, Mailbox, MmsPart, NetAnswer, RelayAnswer, SoundAnswer, SyncEntry};
use ngfxe_emu_script::net;

use super::unsupported;
use crate::drivers::{Net, line_event};
use crate::replay::entry_of;
use crate::session::Session;

impl Session {
    /// An SMS, a call, a hang-up or the operator's settings at the network pump's first point after this step (as
    /// `--sms-in`), logged now, keyed by that point. Logged now, not when the pump runs: the network's script is input
    /// (not saved, kept across a load, like the `--sms-in` list), so a replay must add it in the same epoch and before
    /// the same loads. From any step after the pump's previous point it lands the same.
    pub(super) fn net_command(&mut self, c: &Command, what: &NetHost, steps: u64) {
        let Some(n) = self.network_node() else {
            self.drivers
                .events
                .push(unsupported(steps, "a host event (no network)"));
            return;
        };
        let r = net::command(&mut Net(&mut self.assembled.machine.nodes_mut()[n]), what, steps);
        match (r, entry_of(c)) {
            (Some(at), Some(entry)) => self.drivers.events.push(Event::Replay(ReplayRecord {
                epoch: self.drivers.epoch,
                step: at,
                entry,
            })),
            _ => self
                .drivers
                .events
                .push(unsupported(steps, "another host event (the network's script is full)")),
        }
    }

    /// [`Session::net_command`] for one that only a session with an option takes (`on`; `what_not` says what is
    /// missing): its log says at its start that it may hold one.
    pub(super) fn net_command_if(&mut self, on: bool, what_not: &str, c: &Command, what: &NetHost, steps: u64) {
        if on {
            self.net_command(c, what, steps);
        } else {
            self.drivers.events.push(unsupported(steps, what_not));
        }
    }

    /// The internet port: the host's answer applied at this stop, logged only when a request waited for it.
    pub(super) fn internet_answer(&mut self, c: &Command, a: &NetAnswer, steps: u64) {
        let answer = crate::internet::answer(a);
        let taken = self
            .assembled
            .machine
            .nodes_mut()
            .iter_mut()
            .any(|n| n.world().internet_answer(&answer));
        self.offered(c, steps, taken, || {
            Some(format!(
                "session: the internet's answer to request {} came when nothing waited for it (the gateway had \
                 answered it itself, or a load came between): dropped",
                a.id
            ))
        });
    }

    /// The relay: the host's answer applied at this stop, logged only when a link took it. Late octets or a close for
    /// a link the gateway ended are dropped without a line.
    pub(super) fn relay_answer(&mut self, c: &Command, a: &RelayAnswer, steps: u64) {
        let answer = crate::relay::answer(a);
        let taken = self
            .assembled
            .machine
            .nodes_mut()
            .iter_mut()
            .any(|n| n.world().relay_answer(&answer));
        self.offered(c, steps, taken, || {
            matches!(a, RelayAnswer::Opened { .. }).then(|| {
                format!(
                    "session: the host opened link {} after the gateway had given up on it: dropped",
                    a.id()
                )
            })
        });
    }

    /// A message for the phone: applied at this stop, logged only when an MMSC took it.
    pub(super) fn mms_in(&mut self, c: &Command, from: &str, subject: &str, parts: &[MmsPart], steps: u64) {
        let m = crate::mms::message(from, subject, parts);
        let mut why = String::from("this phone's network has no MMSC (--net gprs=1,internet=operator)");
        let mut took = false;
        for n in self.assembled.machine.nodes_mut() {
            match n.world().mms_in(&m) {
                Ok(_) => {
                    took = true;
                    break;
                }
                Err(w) => why = w,
            }
        }
        self.offered(c, steps, took, || {
            Some(format!(
                "session: the multimedia message for the phone was not taken: {why}"
            ))
        });
    }

    /// A mail for the phone: applied at this stop, logged only when a mail service took it.
    pub(super) fn mail_in(&mut self, c: &Command, from: &str, subject: &str, parts: &[MmsPart], steps: u64) {
        let m = crate::mms::message(from, subject, parts);
        let mut why = String::from("this phone's network has no mail service (--net gprs=1,internet=operator,mail=on)");
        let mut took = false;
        for n in self.assembled.machine.nodes_mut() {
            match n.world().mail_in(&m) {
                Ok(_) => {
                    took = true;
                    break;
                }
                Err(w) => why = w,
            }
        }
        self.offered(c, steps, took, || {
            Some(format!("session: the mail for the phone was not taken: {why}"))
        });
    }

    /// The phone's mailbox as the host kept it: applied at this stop, logged only when a mail service took it, in a
    /// session whose log names the option (a build that does not know the record refuses such a log).
    pub(super) fn mailbox_back(&mut self, c: &Command, kept: &Mailbox, steps: u64) {
        let mut why = String::from("nobody keeps this phone's mailbox (--mailbox, with --net mail=on)");
        let mut took = false;
        if self.options.net.cell.mailbox_on() {
            let kept = crate::mailbox::kept(kept);
            for n in self.assembled.machine.nodes_mut() {
                match n.world().mailbox_back(&kept) {
                    Ok(()) => {
                        took = true;
                        break;
                    }
                    Err(w) => why = w,
                }
            }
        }
        self.offered(c, steps, took, || {
            Some(format!("session: the phone's mailbox was not put back: {why}"))
        });
        self.mailbox();
    }

    /// Entries for the phone's Sync program: applied at this stop, logged only when a Sync service took them.
    pub(super) fn sync_in(&mut self, c: &Command, entries: &[SyncEntry], again: bool, steps: u64) {
        let all = crate::sync::entries(entries);
        let mut why = String::from("this phone's network has no Sync service (--net gprs=1,internet=operator,sync=on)");
        let mut took = false;
        for n in self.assembled.machine.nodes_mut() {
            match n.world().sync_in(&all, again) {
                Ok(_) => {
                    took = true;
                    break;
                }
                Err(w) => why = w,
            }
        }
        self.offered(c, steps, took, || {
            Some(format!(
                "session: the entries for the phone's Sync program were not taken: {why}"
            ))
        });
        // the host hears what the service keeps now, not only after the phone's next slice
        self.sync_report();
    }

    /// The Sync service as a computer at the phone brings it back: applied at this stop, logged only when it was taken.
    pub(super) fn sync_put_back(&mut self, c: &Command, octets: &[u8], steps: u64) {
        let mut why = String::from("this phone has no network");
        let mut took = false;
        for n in self.assembled.machine.nodes_mut() {
            match n.world().sync_back(octets) {
                Ok(()) => {
                    took = true;
                    break;
                }
                Err(w) => why = w,
            }
        }
        self.offered(c, steps, took, || {
            Some(format!(
                "session: what the computer synchronised was not kept by the Sync service: {why}"
            ))
        });
        self.sync_report();
    }

    /// The MMSC's echo on or off: logged only when an MMSC took it.
    pub(super) fn mms_echo(&mut self, c: &Command, on: bool, steps: u64) {
        let taken = self
            .assembled
            .machine
            .nodes_mut()
            .iter_mut()
            .any(|n| n.world().mms_echo(on));
        self.offered(c, steps, taken, || {
            Some(String::from(
                "session: the MMSC's echo: this phone's network has no MMSC (--net gprs=1,internet=operator): ignored",
            ))
        });
    }

    /// A suite offered over the air ([`Command::OtaOffer`]) to the first node whose network takes it, answered with an
    /// [`Event::OtaOffered`] and logged only when a network took it. Not inlined, so its strings stay in its frame.
    #[inline(never)]
    pub(super) fn ota_offer(&mut self, c: &Command, jad: &[u8], jar: &[u8], steps: u64) {
        let mut why = String::from("this phone's network has no internet for it (--net gprs=1,internet=operator)");
        let mut url = None;
        for n in self.assembled.machine.nodes_mut() {
            match n.world().ota_offer(jad, jar) {
                Ok(u) => {
                    url = Some(u);
                    break;
                }
                Err(w) => why = w,
            }
        }
        let taken = url.is_some();
        let (offered, line) = match url {
            Some(u) => {
                let text = format!("session: a suite offered over the air at {u}");
                (Ok(u), Line::out(text))
            }
            None => {
                let text = format!("session: the suite was not offered over the air: {why}");
                (Err(why), Line::err(text))
            }
        };
        self.drivers
            .events
            .push(Event::OtaOffered(ngfxe_emu_proto::payload::OtaAnswer {
                step: steps,
                offered,
                line,
            }));
        self.offered(c, steps, taken, || None);
    }

    /// The push-to-talk link: a frame applied at this stop, logged only when a service took it.
    pub(super) fn poc_frame(&mut self, c: &Command, f: &[u8], steps: u64) {
        let taken = self
            .assembled
            .machine
            .nodes_mut()
            .iter_mut()
            .any(|n| n.world().poc_frame(f));
        self.offered(c, steps, taken, || {
            Some(String::from(
                "session: a push-to-talk link frame came with no service to take it (--net poc=on): dropped",
            ))
        });
    }

    /// A built-in sound: checked, given at this stop, logged only when the machine waited for it.
    pub(super) fn sound_answer(&mut self, c: &Command, a: &SoundAnswer, steps: u64) {
        match crate::sounds::content(a) {
            Ok(content) => {
                let taken = self
                    .assembled
                    .machine
                    .nodes_mut()
                    .iter_mut()
                    .any(|n| n.sound_supply(a.sha256, &content));
                self.offered(c, steps, taken, || {
                    Some(format!(
                        "session: the built-in sound {} came when nothing waited for it: dropped",
                        ngfxe_digest::Hex(&a.sha256)
                    ))
                });
            }
            Err(why) => self.drivers.events.push(line_event(
                steps,
                Stream::Stderr,
                format!(
                    "session: the built-in sound {} refused: {why}",
                    ngfxe_digest::Hex(&a.sha256)
                ),
            )),
        }
    }
}
