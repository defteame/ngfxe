// SPDX-License-Identifier: MPL-2.0

//! The MMSC's notifications to the phone (the MMSC is `ngfxe_ipnet::mms`, section `net.mms`; the host reaches it
//! through `crate::operator`). A notification (`m-notification-ind`) travels like the operator's settings
//! ([`crate::ota`]): a connectionless WSP Push with `X-Wap-Application-Id` 4 (the MMS user agent) and content type
//! `application/vnd.wap.mms-message`, to push port 2948 in a port-addressed binary short message from the service
//! centre. The five measured phones take it and fetch the message at once \[C:run\]. A delivery report on a message the
//! phone sent (`m-delivery-ind`) comes the same way, once.

use ngfxe_media::{mms as pdu, wsp as encodings};

use crate::ota::{Message, prov, wsp};
use crate::{CStr, Effects, Vnet, vout};

/// `X-Wap-Application-Id` (WAP-230 table 39: `0x2F`) with the MMS user agent's id (OMNA's push application ids:
/// `x-wap-application:mms.ua` is 4), both short integers.
const APP_ID_MMS: [u8; 2] = [0x80 | 0x2F, 0x80 | 0x04];
/// `application/vnd.wap.mms-message` as a short integer (OMNA's well-known number).
const MEDIA_MMS: u8 = 0x80 | encodings::MMS_MESSAGE;

/// Seconds after the phone registers from off in which it may lose a notification it takes \[S\]. The 7250i 05.41 and
/// the 6220 04.08 never ask for the message of one taken up to 48 s after their power key, and fetch that of one taken
/// from 63 s on \[C:run\]; they register about 6 s after the key.
const MAY_LOSE_S: u64 = 60;
/// When such a notification goes once more, seconds after the phone registered \[S\].
const AGAIN_S: u64 = 70;

/// What `pdu` is, for a line: the MMSC's notification of a message, or a delivery report.
fn what(pdu: &[u8]) -> &'static str {
    if pdu::kind(pdu) == Some(pdu::ty::DELIVERY_IND) {
        "delivery report"
    } else {
        "notification"
    }
}

/// The notification or delivery report, as far as it goes, in a short message's user data (header length octet, header,
/// datagram) that is the first part of its push: after the header come the transaction id, the Push PDU type, a
/// one-octet headers length, the headers, the first of them the content type `application/vnd.wap.mms-message`, and the
/// notification or report.
pub(crate) fn notification(ud: &[u8]) -> Option<&[u8]> {
    let p = ud.get(1 + usize::from(*ud.first()?)..)?;
    let headers = usize::from(*p.get(2)?);
    (p[1] == wsp::PDU_PUSH && p.get(3) == Some(&MEDIA_MMS)).then(|| p.get(3 + headers..).unwrap_or(&[]))
}

/// The push carrying `pdu`, a notification or a delivery report, transaction `tid`.
#[must_use]
pub fn push(tid: u8, pdu: &[u8]) -> Message {
    Message {
        pdu: wsp::push(tid, &[MEDIA_MMS], &APP_ID_MMS, pdu),
        dst: prov::PORT,
        src: prov::SRC_PORT,
    }
}

impl Vnet {
    /// The phone registered from off: within [`MAY_LOSE_S`] it may lose what the MMSC sends it. A notification taken
    /// then goes again ([`Vnet::mms_taken`]); a delivery report waits, as the phone doesn't answer one.
    pub(crate) fn mms_registered(&mut self) {
        self.registered_at = Some(self.now);
        if self.user_plane.ip.mms().is_some() {
            self.ip_now().0.mms_hold_reports(MAY_LOSE_S);
        }
    }

    /// The phone took a short message with the notification that begins with `start`. Within [`MAY_LOSE_S`] after it
    /// registered from off the MMSC sends it once more, [`AGAIN_S`] after it registered, unless the phone has answered
    /// it by then. One taken later goes once.
    pub(crate) fn mms_taken(&mut self, start: &[u8]) {
        let Some(at) = self.registered_at else {
            return;
        };
        let up = self.now.saturating_sub(at) / self.machine_hz;
        if up < MAY_LOSE_S {
            self.ip_now().0.mms_again(start, AGAIN_S - up);
        }
    }

    /// Moves the MMSC's notifications and delivery reports into the service centre while it has room, and pages the
    /// phone.
    pub(crate) fn mms_pump(&mut self, fx: &mut Effects) {
        if self.user_plane.ip.mms().is_none() {
            return;
        }
        let Some(o) = self.ota.as_deref() else {
            return;
        };
        if o.room() == 0 {
            return;
        }
        let mut queued = false;
        let on = self.sub.registered;
        let (ip, _) = self.ip_now();
        for pdu in ip.mms_take_pushes(1, on) {
            let Some(o) = self.ota.as_deref_mut() else {
                return;
            };
            let m = push(o.tid, &pdu);
            match o.queue(&m, crate::ota::DCS) {
                Some(of) => {
                    queued = true;
                    vout!(
                        self,
                        fx,
                        "NET  MMS {} for the phone from {}: {} octets in {} message(s)",
                        what(&pdu),
                        CStr(crate::ota::SENDER),
                        m.pdu.len(),
                        of
                    );
                }
                None => vout!(
                    self,
                    fx,
                    "NET  MMS {} for the phone: the service centre is full; dropped",
                    what(&pdu)
                ),
            }
        }
        if queued {
            self.hold_for_programs(fx, false);
        }
        if queued && self.page_left == 0 {
            self.page(fx);
        }
        for n in self.user_plane.ip.take_notes() {
            vout!(self, fx, "NET  {n}");
        }
    }
}
