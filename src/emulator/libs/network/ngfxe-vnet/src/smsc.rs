// SPDX-License-Identifier: MPL-2.0

//! The service centre (SMSC): the short messages it holds for the subscriber ([`HeldSms`], at most `SMS_Q`), taken from
//! the host ([`Vnet::sms_to_ms`]) and dropped once the phone takes or refuses one (`mt_pop`), and its handling of an
//! unanswered page (TS 23.040's MNRF, retries after [`SC_RETRY_S`]). Its state is in `net` (`mt`, `mt_n`, `rp_ref`,
//! `mnrf`, `sc_retry_at`, `sc_tries`). Delivery on a dedicated channel (CP and RP, 24.011) is in `msc.rs`, the page in
//! `bss/paging.rs`.

use ngfxe_gsm::ie::{self, cstr};
use ngfxe_gsm::sms::{ADDR_MAX, TEXT_MAX};

use crate::{CStr, Effects, Vnet, vout};

/// Short messages held for delivery.
pub(crate) const SMS_Q: usize = 4;

/// The service centre's retries after an unanswered page, in seconds of the network's clock \[S\]. TS 23.040 leaves
/// the schedule to the implementation; three tries at growing intervals reach a phone busy for a minute or two.
pub const SC_RETRY_S: [u64; 3] = [30, 60, 120];

/// A short message the service centre holds for the subscriber, in fixed NUL-terminated buffers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeldSms {
    /// The originator.
    pub from: [u8; ADDR_MAX + 2],
    /// The text.
    pub text: [u8; TEXT_MAX + 1],
}

impl Default for HeldSms {
    fn default() -> Self {
        HeldSms {
            from: [0; ADDR_MAX + 2],
            text: [0; TEXT_MAX + 1],
        }
    }
}

impl Vnet {
    /// The page went unanswered. With short messages or settings held, marks the subscriber not reachable (TS 23.040's
    /// MNRF, set when delivery fails for an absent subscriber); the service centre then waits for its next contact
    /// ([`Vnet::sc_alert`]) or retries after the next interval of [`SC_RETRY_S`] ([`Vnet::sc_pump`]), and after the
    /// third retry waits only for a contact.
    pub(crate) fn sc_unreachable(&mut self, fx: &mut Effects) {
        if self.mt_n == 0 && !self.ota_held() {
            return;
        }
        self.mnrf = true;
        match SC_RETRY_S.get(self.sc_tries as usize) {
            Some(&s) => {
                self.sc_retry_at = self.now.wrapping_add(s.wrapping_mul(self.machine_hz));
                vout!(
                    self,
                    fx,
                    "NET  the service centre holds the message: it tries again in {s} s, or when the phone is next seen"
                );
            }
            None => {
                self.sc_retry_at = 0;
                vout!(
                    self,
                    fx,
                    "NET  the service centre holds the message until the phone is next seen"
                );
            }
        }
    }

    /// The subscriber was seen (a paging response, CM service request, location update or any GPRS frame): the VLR's or
    /// SGSN's ready-for-SM and the HLR's alert to the service centre (TS 23.040; TS 29.002's alertServiceCentre). If it
    /// was marked not reachable, the service centre pages again (like every page, after any channel in use is
    /// released).
    pub(crate) fn sc_alert(&mut self, fx: &mut Effects, how: &str) {
        if !self.mnrf {
            return;
        }
        self.mnrf = false;
        self.sc_retry_at = 0;
        self.sc_tries = 0;
        vout!(
            self,
            fx,
            "NET  the phone is seen again ({how}): the service centre is alerted"
        );
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// The service centre's retry, if due at `steps` (from the network pump).
    pub(crate) fn sc_pump(&mut self, fx: &mut Effects, steps: u64) {
        if self.sc_retry_at == 0 || steps < self.sc_retry_at {
            return;
        }
        self.sc_retry_at = 0;
        self.sc_tries += 1;
        vout!(
            self,
            fx,
            "NET  the service centre tries again ({} of {})",
            self.sc_tries,
            SC_RETRY_S.len()
        );
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// Queues a short message for the subscriber and pages it (once registered). False when the queue is full or
    /// `from`/`text` do not fit an SMS-DELIVER.
    pub fn sms_to_ms(&mut self, fx: &mut Effects, from: &[u8], text: &[u8]) -> bool {
        let (from, text) = (cstr(from), cstr(text));
        let mut probe = [0u8; 200];
        let scts = [0u8; 7];
        if self.mt_n as usize >= SMS_Q
            || from.len() >= ADDR_MAX + 2
            || text.len() > TEXT_MAX
            || ngfxe_gsm::sms::deliver(from, text, &scts, &mut probe) == 0
        {
            return false;
        }
        let s = &mut self.mt[self.mt_n as usize];
        self.mt_n += 1;
        ie::strcpy(&mut s.from, from);
        ie::strcpy(&mut s.text, text);
        vout!(
            self,
            fx,
            "NET  sms for the phone from {}: \"{}\"",
            CStr(from),
            CStr(text)
        );
        if self.page_left == 0 {
            self.page(fx);
        }
        true
    }

    /// Drops the head of the queue, moving the rest up. The count is unsigned: with nothing held (a second RP-ACK for
    /// one message, from a second connection) nothing moves and the count wraps, and the saved state keeps it so.
    pub(crate) fn mt_pop(&mut self) {
        let n = self.mt_n as usize;
        if n >= 1 && n <= self.mt.len() {
            self.mt.copy_within(1..n, 0);
        }
        self.mt_n = self.mt_n.wrapping_sub(1);
    }
}
