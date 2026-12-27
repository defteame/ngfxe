// SPDX-License-Identifier: MPL-2.0

//! The host's access to the operator's services: internet requests and answers, relay asks and answers, push-to-talk
//! frames, multimedia messages both ways with the MMSC's echo, mail both ways, the Sync service's entries, the
//! pictures the phone uploads, and Java apps offered over the air. Each enters the operator's IP network
//! (`ngfxe_ipnet`) at the network's clock ([`Vnet::now`]); its packets, lines and notes go out at the next pump
//! ([`Vnet::pump`]). Packets cross at the Gi reference point (`gprs::ggsn`); the MMSC's notifications reach the phone
//! through the service centre (`crate::mms`).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::mailbox::Mailbox;
use ngfxe_emu_core::mms::{MmsMessage, MmsPart, MmsRefused};
use ngfxe_emu_core::sync::{SyncEntry, SyncReport};
use ngfxe_emu_core::upload::Upload;
use ngfxe_ipnet::mms::Part;
use ngfxe_media::mail;

use crate::Vnet;

/// The refusal where the network has no Sync service.
const NO_SYNC: &str = "this network has no Sync service (--net gprs=1,internet=operator,sync=on)";

impl Vnet {
    /// The internet port's requests not yet handed to the host, each once (after a load, every waiting one again); none
    /// without `--net internet=host`.
    pub fn internet_requests(&mut self) -> Vec<ngfxe_ipnet::inet::Request> {
        self.user_plane.ip.take_requests()
    }

    /// Delivers the host's answer to an internet request, at the network's clock, to the connection or transaction
    /// waiting for it; its packets and lines go at the next network pump (`ggsn_poll`). False when nothing waits.
    pub fn internet_answer(&mut self, a: &ngfxe_ipnet::inet::Answer) -> bool {
        let now = self.now;
        self.ip_out().internet_answer(now, a)
    }

    /// The relay's asks for the host, oldest first, each once; none without the relay (`--net relay=on`).
    pub fn relay_asks(&mut self) -> Vec<ngfxe_ipnet::relay::Ask> {
        self.user_plane.ip.relay_take_asks()
    }

    /// Delivers the host's relay answer, at the network's clock, to its link; its packets go at the next network pump.
    /// False when no link with its id waits, or without the relay.
    pub fn relay_answer(&mut self, a: &ngfxe_ipnet::relay::Answer) -> bool {
        let now = self.now;
        self.ip_out().relay_answer(now, a)
    }

    /// The relay's links the host carries, by id ([`ngfxe_ipnet::relay::Relay::carried`]); none without the relay.
    #[must_use]
    pub fn relay_links(&self) -> Vec<u32> {
        self.user_plane.ip.relay().map(|r| r.carried()).unwrap_or_default()
    }

    /// The push-to-talk link's frames for the host, oldest first, each once; none without the service (`--net poc=on`)
    /// or before the far side's hello.
    pub fn poc_frames(&mut self) -> Vec<Vec<u8>> {
        self.user_plane
            .ip
            .poc_mut()
            .map(|s| s.take_frames())
            .unwrap_or_default()
    }

    /// Delivers a frame from the push-to-talk link, at the network's clock, to the service; its packets and lines go at
    /// the next network pump (`ggsn_poll`). False without the service.
    pub fn poc_frame(&mut self, frame: &[u8]) -> bool {
        let now = self.now;
        self.user_plane.ip.poc_frame(now, frame)
    }

    /// Offers a Java app over the air at `apps.operator` (`ngfxe_ipnet::apps`) and returns its descriptor's address.
    /// The note goes at the next network pump.
    ///
    /// # Errors
    ///
    /// Why the suite is not offered: a cell without GPRS or the operator's internet, or the suite's refusal.
    pub fn ota_offer(&mut self, jad: &[u8], jar: &[u8]) -> Result<String, String> {
        if !self.cell.gprs || self.cell.internet == crate::Internet::Off {
            return Err(String::from(
                "this network has no internet for the phone (--net gprs=1,internet=operator)",
            ));
        }
        self.user_plane.ip.ota_offer(jad, jar)
    }

    /// Delivers message `m` for the phone to the operator's MMSC and returns its number. Its lines and notification go
    /// at the next network pump.
    ///
    /// # Errors
    ///
    /// Why the message was not taken: no MMSC (a cell without GPRS, or the operator's internet off), or the MMSC's
    /// refusal.
    pub fn mms_in(&mut self, m: &MmsMessage) -> Result<u32, String> {
        let (ip, _) = self.ip_now();
        ip.mms_deliver(&m.from, &m.subject, parts_in(m))
    }

    /// Puts mail `m` for the phone into its mailbox at the operator's mail service and returns its number; the phone
    /// fetches it when it next looks.
    ///
    /// # Errors
    ///
    /// Why the mail was not taken: no mail service (`--net mail=on` not given, or a cell without GPRS or the operator's
    /// internet), or the service's refusal.
    pub fn mail_in(&mut self, m: &MmsMessage) -> Result<u32, String> {
        let (ip, _) = self.ip_now();
        ip.mail_deliver(&mail::Mail {
            from: m.from.clone(),
            to: m.to.clone(),
            cc: Vec::new(),
            subject: m.subject.clone(),
            parts: parts_in(m),
        })
    }

    /// Puts the phone's mailbox at the mail service back as the host kept it from an earlier start, all of it or none.
    ///
    /// # Errors
    ///
    /// Why it was not taken: no mail service, or the service's refusal.
    pub fn mailbox_back(&mut self, kept: &Mailbox) -> Result<(), String> {
        let (ip, _) = self.ip_now();
        ip.mailbox_back(kept)
    }

    /// The phone's mailbox for a host that keeps it, where it changed since the last call; a message only the first
    /// time.
    pub fn mailbox(&mut self) -> Option<Mailbox> {
        self.user_plane.ip.mail_mut()?.take_box()
    }

    /// The mails the phone sent since the last call, oldest first, each once: its recipients as it named them to the
    /// service, its parts decoded, texts in UTF-8.
    pub fn mail_sent(&mut self) -> Vec<MmsMessage> {
        let sent = self.user_plane.ip.mail_take_sent();
        sent.into_iter()
            .map(|s| {
                let m = mail::read(&s.raw);
                MmsMessage {
                    id: s.id,
                    from: s.from,
                    to: s.to,
                    subject: m.subject,
                    parts: parts_out(m.parts),
                }
            })
            .collect()
    }

    /// Puts entries into the operator's Sync service for the phone's next synchronisation, all of them or none, and
    /// returns how many it had not yet. `again`: what may be at the phone already goes to it too.
    ///
    /// # Errors
    ///
    /// Why they were not taken: no Sync service (`--net sync=on` not given, or a cell without GPRS or the operator's
    /// internet), or the service's refusal.
    pub fn sync_in(&mut self, entries: &[SyncEntry], again: bool) -> Result<u32, String> {
        match self.user_plane.ip.sync_mut() {
            Some(s) => s.put(entries, again),
            None => Err(String::from(NO_SYNC)),
        }
    }

    /// A copy of the operator's Sync service, for a computer that synchronises the phone with its entries; none without
    /// one.
    #[must_use]
    pub fn sync_service(&self) -> Option<crate::SyncService> {
        self.user_plane.ip.sync().map(|s| s.service.clone())
    }

    /// Puts the Sync service in `octets` (`SyncService::octets`) in place of the operator's: what became of the copy.
    ///
    /// # Errors
    ///
    /// Why it was not taken: no Sync service here, or the octets are none.
    pub fn sync_back(&mut self, octets: &[u8]) -> Result<(), String> {
        match self.user_plane.ip.sync_mut() {
            Some(s) => s.put_back(octets),
            None => Err(String::from(NO_SYNC)),
        }
    }

    /// What the Sync service has to tell the host since the last call: how a synchronisation goes, and its entries
    /// where they may have changed.
    pub fn sync_report(&mut self) -> Option<SyncReport> {
        self.user_plane.ip.sync_mut()?.take_report()
    }

    /// The pictures the phone uploads to the operator's picture server, as far as they came since the last call.
    pub fn uploads(&mut self) -> Vec<Upload> {
        self.user_plane.ip.take_uploads()
    }

    /// Turns the MMSC's echo on or off: what the phone sends comes back to it. False without an MMSC.
    pub fn mms_echo(&mut self, on: bool) -> bool {
        self.user_plane.ip.mms_echo(on)
    }

    /// The messages the phone would not take since the last call, oldest first, each once.
    pub fn mms_refused(&mut self) -> Vec<MmsRefused> {
        let told = self.user_plane.ip.mms_take_refused();
        told.into_iter()
            .map(|r| MmsRefused {
                id: r.id,
                octets: r.octets,
                unknown: r.unknown,
            })
            .collect()
    }

    /// The messages the phone sent since the last call, oldest first, each once.
    pub fn mms_sent(&mut self) -> Vec<MmsMessage> {
        self.user_plane
            .ip
            .mms_take_sent()
            .into_iter()
            .map(|m| MmsMessage {
                id: m.id,
                from: m.from,
                to: m.to,
                subject: m.subject,
                parts: parts_out(m.parts),
            })
            .collect()
    }
}

/// A message's parts as the operator's services take them.
fn parts_in(m: &MmsMessage) -> Vec<Part> {
    let each = |p: &MmsPart| Part {
        content_type: p.content_type.clone(),
        name: p.name.clone(),
        content_id: String::new(),
        data: p.data.clone(),
    };
    m.parts.iter().map(each).collect()
}

/// A service's parts as the host takes them.
fn parts_out(parts: Vec<Part>) -> Vec<MmsPart> {
    let each = |p: Part| MmsPart {
        content_type: p.content_type,
        name: p.name,
        data: p.data,
    };
    parts.into_iter().map(each).collect()
}
