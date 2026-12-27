// SPDX-License-Identifier: MPL-2.0

//! What the world gives the phone while it runs, from the command line: the operator's multimedia messages (`--mms-in`,
//! `--mms-echo`, `--mms-out`: [`super::mms`]), mails (`--mail-in`, `--mail-out`: [`super::mail`]) and the mailbox kept
//! between runs (`--mailbox`: [`super::mailbox`]), entries of the Sync service (`--sync-in`, `--sync-out`:
//! [`super::sync`]), pictures the phone uploads (`--pictures-out`: [`super::pictures`]), Java apps over the air
//! (`--ota-offer`: [`super::ota`]) and accessories plugged in and out (`--plug`, `--unplug`: [`super::plug`]). Each is
//! read before anything runs and given at the top of a slice: a message, a mail, entries or an accessory exactly at its
//! step (a slice ends there), the mailbox, the echo and the apps before the first.

use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_proto::payload::{Mailbox, MmsPart, SyncReport, Upload};
use ngfxe_emu_session::Session;

use super::due::Due;
use super::front::Front;
use super::mail::{self, Mail};
use super::mailbox::{self, Kept};
use super::mms::{self, Mms};
use super::ota::{self, Ota};
use super::sync::{self, Sync};
use super::{pictures, plug};

/// What is still to give.
#[derive(Default)]
pub(super) struct World {
    /// `--mms-in`, `--mms-echo`, `--mms-out`.
    mms: Option<Box<Mms>>,
    /// `--mail-in`, `--mail-out`.
    mail: Option<Box<Mail>>,
    /// `--mailbox`.
    mailbox: Option<Box<Kept>>,
    /// `--sync-in`, `--sync-out`.
    sync: Option<Box<Sync>>,
    /// `--pictures-out`.
    pictures: Option<String>,
    /// `--ota-offer`'s suites, not yet given.
    ota: Option<Box<Ota>>,
    /// `--plug` and `--unplug`, not yet given.
    plugs: Option<Box<Due>>,
}

impl World {
    /// Reads the flags before anything runs (`--mms-in`'s pictures, `--mail-in`'s and `--sync-in`'s files,
    /// `--mailbox`'s mails, `--ota-offer`'s suites, `--plug`'s and `--unplug`'s accessories), or why not. Never inlined, to stay out of the
    /// session's frame.
    #[inline(never)]
    pub(super) fn read(o: &SessionOptions, front: &Front) -> Result<World, String> {
        let mms = mms::parse(&front.mms_in, front.mms_echo, front.mms_out.as_ref())?;
        let mail = mail::parse(&front.mail_in, front.mail_out.as_ref())?;
        let mailbox = mailbox::parse(o, front.mailbox.as_ref())?;
        let sync = sync::parse(&front.sync_in, front.sync_out.as_ref())?;
        let internet =
            o.net.cell.on && o.net.cell.gprs && o.net.cell.internet != ngfxe_emu_proto::options::Internet::Off;
        let ota = ota::parse(&front.ota_offer, internet)?;
        let plugs = plug::parse(&front.plug, &front.unplug)?;
        Ok(World {
            mms,
            mail,
            mailbox,
            sync,
            pictures: front.pictures_out.clone(),
            ota,
            plugs,
        })
    }

    /// What is due by now, to the session: `--mms-in`'s messages and `--mms-echo`, `--mail-in`'s mails, `--sync-in`'s
    /// entries, `--plug`'s and `--unplug`'s accessories, `--mailbox`'s mails and `--ota-offer`'s suites (all of them,
    /// before the first slice).
    pub(super) fn give(&mut self, s: &mut Session) {
        if let Some(m) = self.mms.as_mut() {
            m.give(s);
        }
        // the mailbox before a mail comes into it
        if let Some(m) = self.mailbox.as_mut() {
            m.give(s);
        }
        if let Some(m) = self.mail.as_mut() {
            m.give(s);
        }
        if let Some(e) = self.sync.as_mut() {
            e.give(s);
        }
        if let Some(p) = self.plugs.as_mut() {
            p.give(s);
        }
        if let Some(o) = self.ota.as_mut() {
            o.give(s);
        }
    }

    /// The step the next message, mail or accessory is given at, after `now`: a slice ends there exactly.
    pub(super) fn next(&self, now: u64) -> Option<u64> {
        let mms = self.mms.as_ref().and_then(|m| m.next(now));
        let plug = self.plugs.as_ref().and_then(|p| p.next(now));
        let mail = self.mail.as_ref().and_then(|m| m.next(now));
        let sync = self.sync.as_ref().and_then(|e| e.next(now));
        mms.into_iter().chain(mail).chain(sync).chain(plug).min()
    }

    /// A message the phone sent: saved under `--mms-out`, its line (or why it was not).
    pub(super) fn sent(&self, id: u32, parts: &[MmsPart]) -> Option<String> {
        self.mms.as_ref().and_then(|m| m.sent(id, parts))
    }

    /// A mail the phone sent: saved under `--mail-out`, its line (or why it was not).
    pub(super) fn mail_sent(&self, id: u32, parts: &[MmsPart]) -> Option<String> {
        self.mail.as_ref().and_then(|m| m.sent(id, parts))
    }

    /// The mailbox changed: written under `--mailbox`, its line (or why it was not).
    pub(super) fn mailbox_told(&mut self, now: &Mailbox) -> Option<String> {
        self.mailbox.as_mut().and_then(|m| m.told(now))
    }

    /// What the Sync service tells: its entries saved under `--sync-out`, its line (or why they were not).
    pub(super) fn sync_told(&self, r: &SyncReport) -> Option<String> {
        self.sync.as_ref().and_then(|s| s.told(r))
    }

    /// A picture the phone uploads: saved under `--pictures-out`, its line (or why it was not).
    pub(super) fn uploaded(&self, u: &Upload) -> Option<String> {
        pictures::told(self.pictures.as_ref()?, u)
    }
}
