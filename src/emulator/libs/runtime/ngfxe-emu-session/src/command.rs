// SPDX-License-Identifier: MPL-2.0

//! [`Session::command`], by part:
//!
//! | Part | Commands |
//! |---|---|
//! | `keys` | `Key`, `Hold`, `Plug`, `Sensor`, `Pose`, `Pointer`: queued for the next step, logged when they land ([`Keys`]) |
//! | `links` | `LinkBytes`, `OpenLink` |
//! | `live` | `CameraFrame`, `MicPcm`, `Supply`: logged as what the machine takes in |
//! | `network` | `SmsIn`, `CallIn`, `Hangup`, `SettingsIn`, `ServiceIn`, `BroadcastIn`, `PortIn`, `SmartIn`, `FlashIn`, `PositionIn`, `TimeIn` into the network's script; the other host answers |
//! | `snapshot` | `Screenshot`, `SaveSnapshot`, `LoadSnapshot` |
//!
//! `Pause` and `Resume` are the session's; no machine of this build takes `Battery`.

mod keys;
mod links;
mod live;
mod network;
mod snapshot;

use alloc::format;
use alloc::string::String;

use ngfxe_emu_proto::api::{Command, Event, ReplayRecord};
use ngfxe_emu_proto::common::Stream;
use ngfxe_emu_proto::options::NetHost;

pub(crate) use keys::Keys;

use crate::drivers::line_event;
use crate::replay::entry_of;
use crate::session::Session;

/// The diagnostic for a command that cannot be applied; the command is not logged.
fn unsupported(step: u64, what: &str) -> Event {
    line_event(
        step,
        Stream::Stderr,
        format!("session: {what} is not supported by this machine; the command is dropped"),
    )
}

impl Session {
    /// Applies a command through its scripted twin's driver, in its slot ([`Command`]
    /// names each slot). One that cannot be applied is dropped with a diagnostic.
    pub fn command(&mut self, c: Command) {
        let steps = self.steps();
        match c {
            Command::Key { key, down } => self.key(key, down, steps),
            Command::Hold { key, ms } => self.hold(key, ms, steps),
            Command::Plug { what, action } => self.plug(what, action, steps),
            Command::Sensor { id, value } => self.sensor(id, value, steps),
            Command::Pose(id) => self.pose_in(id, steps),
            Command::SmsIn { ref from, ref text } => {
                let what = NetHost::Sms {
                    from: from.clone(),
                    text: text.clone(),
                };
                self.net_command(&c, &what, steps);
            }
            Command::CallIn { ref from } => {
                let what = NetHost::Call { from: from.clone() };
                self.net_command(&c, &what, steps);
            }
            Command::Hangup => self.net_command(&c, &NetHost::Hangup, steps),
            Command::HangupOf { ref peer } => {
                let what = NetHost::HangupOf { peer: peer.clone() };
                self.net_command(&c, &what, steps);
            }
            Command::SettingsIn { format } => self.net_command(&c, &NetHost::Settings { format }, steps),
            Command::ServiceIn {
                opens,
                ref url,
                ref text,
            } => {
                let what = NetHost::Service {
                    opens,
                    url: url.clone(),
                    text: text.clone(),
                };
                let on = self.options.net.cell.push;
                self.net_command_if(
                    on,
                    "a service message (no push server: --net push=on)",
                    &c,
                    &what,
                    steps,
                );
            }
            Command::BroadcastIn {
                topic,
                ref language,
                ref text,
            } => {
                let what = NetHost::Broadcast {
                    topic,
                    language: language.clone(),
                    text: text.clone(),
                };
                let on = self.options.net.cell.broadcast;
                self.net_command_if(on, "a cell broadcast (none here: --net broadcast=on)", &c, &what, steps);
            }
            Command::PortIn {
                ref from,
                port,
                ref text,
            } => {
                let what = NetHost::Port {
                    from: from.clone(),
                    port,
                    text: text.clone(),
                };
                let on = self.options.net.cell.push;
                self.net_command_if(
                    on,
                    "a text for a port (no push server: --net push=on)",
                    &c,
                    &what,
                    steps,
                );
            }
            Command::SmartIn {
                ref from,
                kind,
                ref content,
            } => {
                let what = NetHost::Smart {
                    from: from.clone(),
                    kind,
                    content: content.clone(),
                };
                let on = self.options.net.cell.push;
                self.net_command_if(on, "a special text (no push server: --net push=on)", &c, &what, steps);
            }
            Command::FlashIn { ref from, ref text } => {
                let what = NetHost::Flash {
                    from: from.clone(),
                    text: text.clone(),
                };
                let on = self.options.net.cell.push;
                self.net_command_if(on, "a flash text (no push server: --net push=on)", &c, &what, steps);
            }
            Command::PositionIn { notice, ref from } => {
                let from = from.clone();
                self.net_command(&c, &NetHost::Position { notice, from }, steps);
            }
            Command::TimeIn {
                clock,
                zone_q,
                dst,
                page,
            } => {
                let what = NetHost::Time {
                    clock,
                    zone_q,
                    dst,
                    page,
                };
                let on = self.options.net.cell.clock_again;
                self.net_command_if(on, "a clock for the network", &c, &what, steps);
            }
            Command::Pointer { display, x, y, down } => self.pointer(display, (x, y), down, steps),
            Command::Battery(_) => self.drivers.events.push(unsupported(
                steps,
                "changing the battery while the machine runs (its sections are the build's)",
            )),
            Command::Pause => self.paused = true,
            Command::Resume => self.paused = false,
            Command::Screenshot => self.screenshot(&c, steps),
            Command::SaveSnapshot => self.save_snapshot(&c, steps),
            Command::LoadSnapshot(bytes) => {
                let epoch = self.drivers.epoch;
                self.load(&bytes, steps, epoch);
            }
            Command::LinkBytes { link, bytes } => self.link_bytes(link, bytes, steps),
            Command::OpenLink { link } => self.open_link(&c, link, steps),
            Command::CameraFrame {
                width,
                height,
                format,
                data,
            } => self.camera_frame((width, height, format), &data, steps),
            Command::MicPcm {
                rate,
                channels,
                samples,
            } => self.mic_pcm((rate, channels), &samples, steps),
            Command::Supply(supply) => self.supply(supply, steps),
            Command::InternetAnswer(ref a) => self.internet_answer(&c, a, steps),
            Command::RelayAnswer(ref a) => self.relay_answer(&c, a, steps),
            Command::MmsIn {
                ref from,
                ref subject,
                ref parts,
            } => self.mms_in(&c, from, subject, parts, steps),
            Command::MailIn {
                ref from,
                ref subject,
                ref parts,
            } => self.mail_in(&c, from, subject, parts, steps),
            Command::SyncIn { ref entries, again } => self.sync_in(&c, entries, again, steps),
            Command::SyncBack(ref octets) => self.sync_put_back(&c, octets, steps),
            Command::MailboxBack(ref kept) => self.mailbox_back(&c, kept, steps),
            Command::OtaOffer { ref jad, ref jar } => self.ota_offer(&c, jad, jar, steps),
            Command::MmsEcho(on) => self.mms_echo(&c, on, steps),
            Command::SoundAnswer(ref a) => self.sound_answer(&c, a, steps),
            Command::PocFrame(ref f) => self.poc_frame(&c, f, steps),
        }
    }

    /// Logs `c`, applied at this stop, at `steps` in this epoch, if the log keeps such a command.
    fn log_now(&mut self, c: &Command, steps: u64) {
        if let Some(entry) = entry_of(c) {
            self.drivers.events.push(Event::Replay(ReplayRecord {
                epoch: self.drivers.epoch,
                step: steps,
                entry,
            }));
        }
    }

    /// A command offered to the nodes at this stop: logged if one took it, else `dropped`'s line, if any, on stderr.
    fn offered(&mut self, c: &Command, steps: u64, taken: bool, dropped: impl FnOnce() -> Option<String>) {
        if taken {
            self.log_now(c, steps);
        } else if let Some(text) = dropped() {
            self.drivers.events.push(line_event(steps, Stream::Stderr, text));
        }
    }
}
