// SPDX-License-Identifier: MPL-2.0

//! The phone's mailbox at the operator's mail service, kept in the phone's folder (`ngfxe_app_model::mailbox`): the
//! service begins each start with an empty one, so the driver puts back what the folder has as the phone opens and
//! writes each change as the session tells it. A phone that keeps no state keeps no mailbox either; a phone that
//! restores a snapshot has the snapshot's, which the session tells whole and the folder then holds.

use ngfxe_app_model::folder::MAILBOX_DIR;
use ngfxe_app_model::mailbox::{Change, Folder};
use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::payload::Mailbox;
use ngfxe_emu_session::Session;
use ngfxe_hostlink::Opens;

use super::Phone;
use super::host::{Host, Job};

/// Gives the session `s` the mailbox `kept` in the folder before its first slice, unless it is `restoring` a snapshot
/// or its network has no mail service (the folder keeps it then); returns what the folder has.
pub(super) fn back(s: &mut Session, kept: Option<Mailbox>, restoring: bool) -> Folder {
    let folder = Folder::of(kept.as_ref());
    if let Some(m) = kept
        && !restoring
        && s.options().net.cell.mailbox_on()
    {
        s.command(Command::MailboxBack(m));
    }
    folder
}

impl<E: Opens> Phone<E> {
    /// The mailbox changed: the folder follows.
    pub(super) fn mailbox_told(&mut self, h: &mut impl Host, now: &Mailbox) {
        let Some(folder) = &mut self.mailbox else { return };
        let at = |name: &str| format!("{}/{MAILBOX_DIR}/{name}", self.dir);
        for c in folder.takes(now) {
            h.job(match c {
                Change::Write { name, bytes } => Job::Write { path: at(&name), bytes },
                Change::Remove { name } => Job::Remove { path: at(&name) },
            });
        }
    }
}
