// SPDX-License-Identifier: MPL-2.0

//! The MMSC's notifications to the phone (the MMSC is `ngfxe_ipnet::mms`, section `net.mms`; the host reaches it
//! through `crate::operator`). A notification (`m-notification-ind`) travels like the operator's settings
//! ([`crate::ota`]): a connectionless WSP Push with `X-Wap-Application-Id` 4 (the MMS user agent) and content type
//! `application/vnd.wap.mms-message`, to push port 2948 in a port-addressed binary short message from the service
//! centre. The five measured phones take it and fetch the message at once \[C:run\].

use ngfxe_media::wsp as encodings;

use crate::ota::{Message, prov, wsp};
use crate::{CStr, Effects, Vnet, vout};

/// `X-Wap-Application-Id` (WAP-230 table 39: `0x2F`) with the MMS user agent's id (OMNA's push application ids:
/// `x-wap-application:mms.ua` is 4), both short integers.
const APP_ID_MMS: [u8; 2] = [0x80 | 0x2F, 0x80 | 0x04];
/// `application/vnd.wap.mms-message` as a short integer (OMNA's well-known number).
const MEDIA_MMS: u8 = 0x80 | encodings::MMS_MESSAGE;

/// Whether a short message's user data (header length octet, header, datagram) is the first part of an MMS
/// notification push: after the header come the transaction id, the Push PDU type, a one-octet headers length and the
/// content type `application/vnd.wap.mms-message`.
pub(crate) fn is_notification(ud: &[u8]) -> bool {
    let Some(&h) = ud.first() else {
        return false;
    };
    let p = ud.get(1 + usize::from(h)..).unwrap_or(&[]);
    p.get(1) == Some(&wsp::PDU_PUSH) && p.get(3) == Some(&MEDIA_MMS)
}

/// The push carrying notification `pdu`, transaction `tid`.
#[must_use]
pub fn push(tid: u8, pdu: &[u8]) -> Message {
    Message {
        pdu: wsp::push(tid, &[MEDIA_MMS], &APP_ID_MMS, pdu),
        dst: prov::PORT,
        src: prov::SRC_PORT,
    }
}

impl Vnet {
    /// Moves the MMSC's notifications into the service centre while it has room, and pages the phone.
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
        let (ip, _) = self.ip_now();
        for pdu in ip.mms_take_pushes(1) {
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
                        "NET  MMS notification for the phone from {}: {} octets in {} message(s)",
                        CStr(crate::ota::SENDER),
                        m.pdu.len(),
                        of
                    );
                }
                None => vout!(
                    self,
                    fx,
                    "NET  MMS notification for the phone: the service centre is full; dropped"
                ),
            }
        }
        if queued && self.page_left == 0 {
            self.page(fx);
        }
        for n in self.user_plane.ip.take_notes() {
            vout!(self, fx, "NET  {n}");
        }
    }
}
