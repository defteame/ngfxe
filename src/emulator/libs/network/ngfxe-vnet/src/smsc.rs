// SPDX-License-Identifier: MPL-2.0

//! The service centre (SMSC): the short messages it holds for the subscriber ([`HeldSms`], at most `SMS_Q`), taken from
//! the host ([`Vnet::sms_to_ms`]) and dropped once the phone takes or refuses one (`mt_pop`), and its handling of an
//! unanswered page (TS 23.040's MNRF, retries after [`SC_RETRY_S`]). Its state is in `net` (`mt`, `mt_n`, `rp_ref`,
//! `mnrf`, `sc_retry_at`, `sc_tries`). Delivery on a dedicated channel (CP and RP, 24.011) is in `msc.rs`, the page in
//! `bss/paging.rs`.
//!
//! With the subscriber's services (`services=on`) a text from the phone that asks for a delivery report gets one: every
//! number takes its texts at once. The report is held and goes like a text for the phone.
//!
//! A text longer than one message is held, and goes, as its parts ([`ngfxe_emu_core::sms::parts`]), each a short
//! message of its own under a concatenation header. The phone puts them together. A text for a program in the phone that
//! waits at a port ([`Vnet::port_to_ms`]) has the port in that header, and the phone gives it to the program. A flash
//! text ([`Vnet::flash_to_ms`]) says so in TP-DCS, and the phone shows it as it comes.
//!
//! A phone may take what is for a program of its own before that program is up, and lose it. For such a phone
//! ([`Handset::port_wait_s`](crate::ota::Handset::port_wait_s)) the service centre holds what is for its programs for
//! that long after it registers from off, whether it came before or comes meanwhile (`Vnet::hold_for_programs`). A text
//! for its user goes at once, before them. A new phone's programs may take longer still: its first settings wait for
//! those ([`Handset::first_settings_s`](crate::ota::Handset::first_settings_s)), and what else is for them goes behind.
//!
//! A phone without room for a message says so (RP cause 22), and one that is still starting may refuse with that or
//! with cause 111 ([`RP_NOT_READY`](crate::ota::RP_NOT_READY)). The message is kept then, with those of its kind behind it: the texts of the queue,
//! or the pushes of `ota` (`Vnet::keep`). It goes again after each of [`SC_RETRY_S`], as soon as something else is sent
//! to the phone, and when the phone says that it has room again (RP-SMMA; TS 23.040's MCEF, the HLR's flag). After the
//! last try one refused with cause 22 waits for that, and one refused with 111 is dropped. A message refused with any
//! other cause is dropped at once, and so is one for a program refused with 111, but for a push, as phones answer that to
//! what they never take. To the standard 111 is a protocol error like the others (24.011 §8.2.5.4), and keeping a text for
//! it is ngfxe's own choice **\[S\]**: a phone gives it while it starts \[C:run: the 7710 (4.10.0) refuses texts 2 to 8 s
//! after it registered with 22, one 10 s after with 111, and takes one 12 s after\].

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::sms::{PARTS_MAX, parts, port_parts, septets};
use ngfxe_gsm::ie::{self, cstr};
use ngfxe_gsm::sms::{self, ADDR_MAX, Concat, RP_CAUSE_NO_ROOM, SmsSubmit, TEXT_MAX, TextData, UD_MAX};

use crate::{CStr, Effects, Vnet, vlog, vout};

/// Short messages held for delivery: two of the longest texts and a few short ones. Only those held are saved, so
/// the room is no part of `net`'s layout.
pub(crate) const SMS_Q: usize = 2 * PARTS_MAX + 4;

/// The service centre's retries after an unanswered page, in seconds of the network's clock \[S\]. TS 23.040 leaves
/// the schedule to the implementation; three tries at growing intervals reach a phone busy for a minute or two. Also
/// those of a part of the settings the phone refused as not ready (`ota::RP_NOT_READY`). The same wait holds the
/// operator's own settings after the first registration `ota::WELCOME_S` (15 s, a modelling choice: a real operator's
/// device detection takes seconds to minutes), so a phone still starting is not sent them: a 6230 (05.50) refuses a
/// push for its first seconds on the network. That wait is no try.
pub const SC_RETRY_S: [u64; 3] = [30, 60, 120];

/// `Vnet::sc_tries` while the service centre waits for the phone's programs after it registered (`Vnet::settle`): the
/// wait is no retry's.
const SETTLING: u32 = u32::MAX;

// `Vnet::sc_tries` while the phone's refusal keeps a message (`Vnet::keep`): the tries made in its low octet, these
// flags, and in its high half the second `SETTLES` ends at.
/// A text is kept, the head of the queue: no other goes before it.
const TEXT_KEPT: u32 = 0x100;
/// A push is kept, the head of `ota`'s queue.
const PUSH_KEPT: u32 = 0x200;
/// The pushes, and what else is for the phone's programs, wait beside a kept text: for those programs, or with the
/// settings after the first registration. They do until the second in the high half, of the machine's time modulo 2^16.
const SETTLES: u32 = 0x400;
/// Where that second begins.
const UP_AT: u32 = 16;
/// The tries made.
const TRIES: u32 = 0xFF;
/// The tries made when none is left.
const NONE_LEFT: u32 = SC_RETRY_S.len() as u32 + 1;

/// Whom a text is for in the phone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum To {
    /// Its user, who finds it among the messages.
    User,
    /// Its user at once: a flash text.
    Screen,
    /// The program that waits at a port.
    Port(u16),
}

/// A short message the service centre holds for the subscriber, in fixed buffers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HeldSms {
    /// The originator, NUL-terminated.
    pub from: [u8; ADDR_MAX + 2],
    /// The text, NUL-terminated, where it is one message of ASCII characters that are a septet each. Else `READY`
    /// and the message as it goes on the air (`Ready`), in the same octets, so that `net` keeps its layout.
    pub text: [u8; TEXT_MAX + 1],
}

/// A held message's first octet where its user data is ready made. No text begins so: a control character goes as `?`.
const READY: u8 = 0x01;

/// A held message's first octet where it is a delivery report: then the text's reference (TP-MR) and when it was taken
/// and received (TP-SCTS). No text begins so either.
const REPORT: u8 = 0x02;

/// A held message whose user data is ready made: one part of a longer text, a text of one message that ASCII does not
/// hold, a flash text or one for a port. After [`READY`]: the part's number and the parts (1 of 1 for a text of one
/// message), TP-DCS, TP-UDHI, TP-UDL, the octets in use, the octets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Ready {
    /// This part's number, from 1.
    pub(crate) seq: u8,
    /// The text's parts.
    pub(crate) of: u8,
    /// The message.
    pub(crate) data: TextData,
}

impl HeldSms {
    /// Holds `r` from `from`.
    pub(crate) fn ready(from: &[u8], r: &Ready) -> HeldSms {
        let mut s = HeldSms::default();
        ie::strcpy(&mut s.from, from);
        let d = &r.data;
        s.text[..7].copy_from_slice(&[READY, r.seq, r.of, d.dcs, u8::from(d.udhi), d.udl, d.len]);
        s.text[7..7 + UD_MAX].copy_from_slice(&d.ud);
        s
    }

    /// The ready message held, or `None` for a text.
    pub(crate) fn as_ready(&self) -> Option<Ready> {
        let [READY, seq, of, dcs, udhi, udl, len, rest @ ..] = &self.text else {
            return None;
        };
        let mut ud = [0u8; UD_MAX];
        ud.copy_from_slice(rest.get(..UD_MAX)?);
        Some(Ready {
            seq: *seq,
            of: *of,
            data: TextData {
                dcs: *dcs,
                udhi: *udhi != 0,
                udl: *udl,
                len: *len,
                ud,
            },
        })
    }

    /// Holds the delivery report on the text `mr` to `to`, taken and received at `at`.
    fn report(to: &[u8], mr: u8, at: &[u8; 7]) -> HeldSms {
        let mut s = HeldSms::default();
        ie::strcpy(&mut s.from, to);
        s.text[..2].copy_from_slice(&[REPORT, mr]);
        s.text[2..9].copy_from_slice(at);
        s
    }

    /// The delivery report held: the text's reference and its time; `None` for a message.
    fn as_report(&self) -> Option<(u8, [u8; 7])> {
        let [REPORT, mr, rest @ ..] = &self.text else {
            return None;
        };
        rest.first_chunk().map(|at| (*mr, *at))
    }

    /// The SMS-DELIVER that brings it, time stamp `scts`, or a delivery report's SMS-STATUS-REPORT, into `o`; returns its
    /// octets.
    pub(crate) fn deliver(&self, scts: &[u8; 7], o: &mut [u8]) -> usize {
        let from = cstr(&self.from);
        if let Some((mr, at)) = self.as_report() {
            return sms::status_report(mr, from, &at, &at, 0, o) as usize;
        }
        let n = match self.as_ready() {
            Some(r) => sms::deliver_text(from, scts, &r.data, o),
            None => sms::deliver(from, cstr(&self.text), scts, o),
        };
        n as usize
    }

    /// Whether it is for a program of the phone's: the header of its user data names a port.
    pub(crate) fn for_program(&self) -> bool {
        self.as_ready().is_some_and(|r| r.data.udhi && sms::to_port(&r.data.ud))
    }

    /// What it is, for a line: a short message, or a delivery report on one.
    pub(crate) fn what(&self) -> &'static str {
        if self.as_report().is_some() {
            "delivery report"
        } else {
            "sms"
        }
    }

    /// Which part of a longer text it is, for a line: `, part 2 of 3`, or nothing.
    pub(crate) fn which(&self) -> impl fmt::Display + use<> {
        let place = self.as_ready().filter(|r| r.of > 1).map(|r| (r.seq, r.of));
        fmt::from_fn(move |f| match place {
            Some((seq, of)) => write!(f, ", part {seq} of {of}"),
            None => Ok(()),
        })
    }
}

/// A text the phone is sending in parts, kept for the line that tells it whole. Only the lines come from it, so it is
/// no state of the network: never saved, and empty after a load.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(crate) struct FromPhone {
    /// The number it goes to, and its reference: what its parts share.
    to: String,
    reference: u16,
    /// The parts, each once it is here; empty when none is under way.
    parts: Vec<Option<String>>,
}

impl FromPhone {
    /// Whether a part to `to` at `c` belongs to the text under way.
    fn is_of(&self, to: &str, c: Concat) -> bool {
        self.parts.len() == usize::from(c.of) && self.reference == c.reference && self.to == to
    }

    /// The parts here.
    fn here(&self) -> usize {
        self.parts.iter().flatten().count()
    }

    /// What is here of the text, in order.
    fn text(&self) -> String {
        self.parts.iter().flatten().map(String::as_str).collect()
    }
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
    /// Whether something held is for a program of the phone's.
    pub(crate) fn programs_held(&self) -> bool {
        self.ota_held() || self.mt.iter().take(self.mt_n as usize).any(HeldSms::for_program)
    }

    /// How long after the phone registers from off its programs are up, in seconds: [`Vnet::port_wait_s`], or, until it
    /// has had its first settings, as long as those wait on a phone with a wait of its own for them.
    fn programs_wait_s(&self) -> u64 {
        if self.first_settings_held() {
            self.welcome_s()
        } else {
            u64::from(self.port_wait_s)
        }
    }

    /// When the phone's programs are up, in machine ticks, while that is still to come: [`Vnet::programs_wait_s`] after
    /// it registered from off. A saved state doesn't say when that was: `None` in a network that loaded one, until the
    /// phone registers again (a wait already begun is saved, and goes on).
    fn programs_up_at(&self) -> Option<u64> {
        let wait = self.programs_wait_s().wrapping_mul(self.machine_hz);
        let up = self.registered_at?.wrapping_add(wait);
        (self.now < up).then_some(up)
    }

    /// Something is held for the phone's programs, as the phone `registers` from off or as it is queued. Where the phone
    /// would lose it now, the service centre holds it until they are up, and says so. A wait with the settings after the
    /// first registration, which is as long at least, goes on as it is.
    pub(crate) fn hold_for_programs(&mut self, fx: &mut Effects, registers: bool) {
        let with_welcome = self.settling() && self.sc_tries != SETTLING;
        if let Some(up) = self.programs_up_at().filter(|_| registers || !with_welcome) {
            self.settle_until(up);
        }
        if self.settling() {
            self.texts_first();
            self.say_held(fx);
        }
    }

    /// The line for what waits until the phone's programs are up.
    pub(crate) fn say_held(&self, fx: &mut Effects) {
        let s = self
            .settles_at()
            .unwrap_or(self.sc_retry_at)
            .saturating_sub(self.now)
            .div_ceil(self.machine_hz.max(1));
        vout!(
            self,
            fx,
            "NET  what is for the phone's programs is held until they are up, {s} s from now"
        );
    }

    /// While what is for the phone's programs waits, the texts for its user go before it. Each kind keeps its order.
    pub(crate) fn texts_first(&mut self) {
        if self.settling() || self.first_settings_held() {
            let n = (self.mt_n as usize).min(self.mt.len());
            self.mt[..n].sort_by_key(HeldSms::for_program); // stable
        }
    }

    /// `n` more messages of one kind are in the queue: the phone is paged, for what is for its programs once they are up.
    pub(crate) fn mt_added(&mut self, fx: &mut Effects, n: u32) {
        let for_program = self.mt[self.mt_n as usize].for_program();
        self.mt_n += n;
        self.try_now();
        if for_program {
            self.hold_for_programs(fx, false);
        } else {
            self.texts_first();
        }
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// Whether what is sent for the phone's programs now waits until they are up.
    #[must_use]
    pub fn programs_wait(&self) -> bool {
        self.sub.registered && (self.settling() || self.programs_up_at().is_some())
    }

    /// Whether the service centre waits for the phone's programs: after [`Vnet::hold_for_programs`], or, on such a phone,
    /// with the settings after the first registration ([`Vnet::ota_welcome_held`]).
    pub(crate) fn settling(&self) -> bool {
        let loses = self.port_wait_s != 0 || self.first_settings_s() != 0;
        self.kept(SETTLES) || self.sc_retry_at != 0 && (self.sc_tries == SETTLING || (loses && self.ota_welcome_held()))
    }

    /// The service centre waits for the phone's programs until `up`: beside a kept text's own wait, or alone.
    fn settle_until(&mut self, up: u64) {
        if self.kept(TEXT_KEPT) {
            let up_s = up.div_ceil(self.machine_hz.max(1)) as u16;
            self.sc_tries = self.sc_tries & (TEXT_KEPT | TRIES) | SETTLES | u32::from(up_s) << UP_AT;
        } else {
            self.sc_tries = SETTLING;
            self.sc_retry_at = up;
        }
    }

    /// When the wait beside a kept text's ([`SETTLES`]) ends, in machine ticks.
    fn settles_at(&self) -> Option<u64> {
        let hz = self.machine_hz.max(1);
        let now_s = self.now / hz;
        let left = ((self.sc_tries >> UP_AT) as u16).wrapping_sub(now_s as u16) as i16;
        self.kept(SETTLES)
            .then(|| now_s.saturating_add_signed(left.into()).wrapping_mul(hz))
    }

    /// Whether a refusal keeps a message and any of the flags `what` is up.
    fn kept(&self, what: u32) -> bool {
        self.sc_tries != SETTLING && self.sc_tries & (TEXT_KEPT | PUSH_KEPT) != 0 && self.sc_tries & what != 0
    }

    /// Whether a refusal keeps a message.
    pub(crate) fn keeps(&self) -> bool {
        self.kept(TEXT_KEPT | PUSH_KEPT)
    }

    /// Whether a kept message's next try is on: its wait is over, and it hasn't been refused since.
    fn room_try(&self) -> bool {
        self.sc_retry_at == 0 && self.sc_tries & TRIES < NONE_LEFT
    }

    /// Whether a push held in `ota` can go now, as far as the service centre's waits go.
    pub(crate) fn push_may_go(&self) -> bool {
        if self.kept(PUSH_KEPT) {
            self.room_try()
        } else if self.kept(TEXT_KEPT) {
            !self.kept(SETTLES)
        } else {
            self.sc_retry_at == 0 || self.mnrf // the page for one not reachable asks for it
        }
    }

    /// The phone refused the message just sent with `cause`, a text or a `push`. Whether it is kept: for want of room
    /// ([`RP_CAUSE_NO_ROOM`]), or when the phone wasn't ready for it ([`RP_NOT_READY`](crate::ota::RP_NOT_READY)) while a
    /// try is left. The next of [`SC_RETRY_S`] begins, unless a kept message's wait is under way. The other kind goes on: a push needs no room
    /// among the texts, and one kept before gets its own try behind the text's.
    pub(crate) fn keep(&mut self, push: bool, cause: u8) -> bool {
        let mut flags = if push { PUSH_KEPT } else { TEXT_KEPT };
        let mut tries = self.sc_tries;
        let mut settles = None;
        if self.keeps() {
            let waits = self.sc_retry_at != 0;
            flags |= tries & (TEXT_KEPT | SETTLES | u32::MAX << UP_AT) | if waits { tries & PUSH_KEPT } else { 0 };
            tries &= TRIES;
        } else if self.sc_retry_at != 0 {
            if self.settling() || self.ota_welcome_held() {
                settles = Some(core::mem::take(&mut self.sc_retry_at));
                tries = 0;
            } else {
                flags |= PUSH_KEPT; // one the phone wasn't ready for: its wait goes on for both
            }
        }
        if self.sc_retry_at == 0 {
            match SC_RETRY_S.get(tries as usize) {
                Some(&s) => self.wait_s(s),
                None if cause == RP_CAUSE_NO_ROOM => tries = NONE_LEFT,
                None => return false,
            }
        }
        self.sc_tries = flags | tries;
        if let Some(up) = settles {
            self.settle_until(up);
        }
        true
    }

    /// The service centre's wait, of `s` seconds from now.
    fn wait_s(&mut self, s: u64) {
        self.sc_retry_at = self.now.wrapping_add(s.wrapping_mul(self.machine_hz)).max(1);
    }

    /// When the message just kept goes again, for its line.
    pub(crate) fn kept_until(&self) -> impl fmt::Display + use<> {
        let s = self
            .sc_retry_at
            .saturating_sub(self.now)
            .div_ceil(self.machine_hz.max(1));
        let waits = self.sc_retry_at != 0;
        fmt::from_fn(move |f| {
            if waits {
                write!(f, "the service centre tries again in {s} s")
            } else {
                f.write_str("the service centre holds it until the phone has room")
            }
        })
    }

    /// Something more is sent to the phone: what is kept goes with it, before it. That is no try of [`SC_RETRY_S`].
    pub(crate) fn try_now(&mut self) {
        if self.keeps() {
            self.sc_retry_at = 0;
            self.sc_tries = self.sc_tries & !TRIES | (self.sc_tries & TRIES).min(NONE_LEFT - 1);
        }
    }

    /// The phone took a text, or says that it has room (RP-SMMA): nothing is kept any more. A wait for its programs goes
    /// on.
    pub(crate) fn room_again(&mut self) {
        if self.keeps() {
            let up = self.settles_at();
            (self.sc_tries, self.sc_retry_at) = (0, 0);
            if let Some(up) = up {
                self.settle_until(up);
            }
        }
    }

    /// The text at the head of the queue was refused for good, or went without a word of room: a push kept beside it
    /// waits on.
    pub(crate) fn text_dropped(&mut self) {
        if self.kept(PUSH_KEPT) {
            self.sc_tries &= !TEXT_KEPT;
        } else {
            self.room_again();
        }
    }

    /// The push at the head of `ota`'s queue is gone, taken or refused for good: a kept text waits on.
    pub(crate) fn push_over(&mut self) {
        self.sc_tries = if self.kept(TEXT_KEPT) {
            self.sc_tries & !PUSH_KEPT
        } else {
            0
        };
    }

    /// The tries made for what the service centre holds.
    pub(crate) fn tries(&self) -> u32 {
        if self.keeps() {
            self.sc_tries & TRIES
        } else {
            self.sc_tries
        }
    }

    /// The phone registers, but for the update it makes from time to time: it may have been off, or full and started
    /// anew, so what is kept gets its tries again, the first after [`SC_RETRY_S`]'s first wait. **\[S\]** This is the
    /// service centre's own schedule. By TS 23.040 (§3.2.6) no contact ends the wait of a phone without room, only its
    /// word that it has some, or a message that it takes.
    pub(crate) fn tries_anew(&mut self) {
        if self.keeps() {
            self.sc_tries &= !TRIES;
            self.wait_s(SC_RETRY_S[0]);
        }
    }

    /// RP-SMMA (24.011 §7.3.2): the phone has room for messages again.
    pub(crate) fn sc_room(&mut self, fx: &mut Effects) {
        vout!(self, fx, "NET  the phone has room for messages again");
        self.room_again();
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// Whether the message at `at` of the queue is there and can go now: one for a program of the phone's not while the
    /// service centre waits for those, nor before the first settings it holds for them.
    pub(crate) fn mt_due(&self, at: usize) -> bool {
        self.mt_n as usize > at
            && !(self.mt[at].for_program() && (self.settling() || self.first_settings_held()))
            && (!self.kept(TEXT_KEPT) || self.room_try())
    }

    /// The page went unanswered. With short messages or settings held, marks the subscriber not reachable (TS 23.040's
    /// MNRF, set when delivery fails for an absent subscriber); the service centre then waits for its next contact
    /// ([`Vnet::sc_alert`]) or retries after the next interval of [`SC_RETRY_S`] ([`Vnet::sc_pump`]), and after the
    /// third retry waits only for a contact. While it waits for the phone's programs, the end of that wait is the next
    /// try.
    pub(crate) fn sc_unreachable(&mut self, fx: &mut Effects) {
        if (self.mt_n == 0 && !self.ota_held()) || self.settling() {
            return;
        }
        if self.keeps() {
            if !self.sms_due() {
                return; // the page was for something else, and what is kept waits as before
            }
            self.sc_tries = self.tries().min(NONE_LEFT - 1);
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
        if self.sc_tries != SETTLING {
            self.sc_retry_at = 0;
            self.sc_tries = 0;
        }
        vout!(
            self,
            fx,
            "NET  the phone is seen again ({how}): the service centre is alerted"
        );
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// The service centre's retry, if due at `steps` (from the network pump); or the end of its wait with the operator's
    /// settings after the first registration (`Vnet::ota_registered`), or for the phone's programs
    /// (`Vnet::hold_for_programs`): neither is a try.
    pub(crate) fn sc_pump(&mut self, fx: &mut Effects, steps: u64) {
        if self.settles_at().is_some_and(|up| steps >= up) {
            self.say_out(fx);
            self.sc_tries &= TEXT_KEPT | TRIES;
            if self.page_left == 0 {
                self.page(fx);
            }
        }
        if self.sc_retry_at == 0 || steps < self.sc_retry_at {
            return;
        }
        let (welcome, settled) = (self.ota_welcome_held(), self.sc_tries == SETTLING);
        self.sc_retry_at = 0;
        if welcome {
            vout!(
                self,
                fx,
                "NET  settings for the phone go out, {} s after its first registration",
                self.welcome_s()
            );
        } else if settled {
            self.sc_tries = 0;
            self.say_out(fx);
        } else {
            self.sc_tries += 1;
            vout!(
                self,
                fx,
                "NET  the service centre tries again ({} of {})",
                self.tries(),
                SC_RETRY_S.len()
            );
        }
        if self.page_left == 0 {
            self.page(fx);
        }
    }

    /// The line at the end of the wait for the phone's programs.
    fn say_out(&self, fx: &mut Effects) {
        if self.sub.registered && self.programs_held() {
            vout!(
                self,
                fx,
                "NET  what is held for the phone's programs goes out, {} s after it registered",
                self.programs_wait_s()
            );
        }
    }

    /// Queues a text for the subscriber, in as many short messages as it takes, and pages it (once registered). False,
    /// with a line and nothing queued, when `from` is neither a number nor a name ([`ngfxe_emu_core::sms::sender`]),
    /// `text` takes more than [`PARTS_MAX`] or the queue has no room for all of them.
    pub fn sms_to_ms(&mut self, fx: &mut Effects, from: &[u8], text: &str) -> bool {
        self.text_to_ms(fx, from, To::User, text)
    }

    /// Queues a flash text, as [`Vnet::sms_to_ms`] one the phone keeps: it shows this one at once, and keeps it only if
    /// its user asks for that.
    pub fn flash_to_ms(&mut self, fx: &mut Effects, from: &[u8], text: &str) -> bool {
        self.text_to_ms(fx, from, To::Screen, text)
    }

    /// Queues a text for the program in the phone that waits at `port`, as [`Vnet::sms_to_ms`] one for its user. It
    /// comes from the same port, as from the same program in another phone. False too for port 0, which is none.
    pub fn port_to_ms(&mut self, fx: &mut Effects, from: &[u8], port: u16, text: &str) -> bool {
        self.text_to_ms(fx, from, To::Port(port), text)
    }

    /// [`Vnet::sms_to_ms`], [`Vnet::flash_to_ms`] or [`Vnet::port_to_ms`].
    fn text_to_ms(&mut self, fx: &mut Effects, from: &[u8], to: To, text: &str) -> bool {
        let from = cstr(from);
        let cut = match to {
            To::User | To::Screen => parts(text),
            To::Port(_) => port_parts(text),
        };
        let whom = fmt::from_fn(|f| match to {
            To::User => f.write_str("the phone"),
            To::Screen => f.write_str("the phone's screen"),
            To::Port(port) => write!(f, "the phone's port {port}"),
        });
        let alphabet = cut.alphabet();
        let of = cut.clone().count();
        let held = self.mt_n as usize;
        let why_not = if from.len() >= ADDR_MAX + 2 || sms::tp_sender(from, &mut [0; 16]) == 0 {
            Some("that is neither a number nor a name")
        } else if matches!(to, To::Port(0)) {
            Some("there is no such port")
        } else if of > PARTS_MAX {
            Some("the text is too long")
        } else if held.saturating_add(of) > SMS_Q {
            Some("the service centre is full")
        } else {
            None
        };
        if let Some(why) = why_not {
            vout!(self, fx, "NET  sms for {whom} from {}: {why}", CStr(from));
            return false;
        }
        if matches!(to, To::User) && of == 1 && is_plain(text) {
            let s = &mut self.mt[held];
            ie::strcpy(&mut s.from, from);
            ie::strcpy(&mut s.text, text.as_bytes());
        } else {
            // grows with every text taken (each part sent moves one on), so no two held texts share it
            let reference = self.rp_ref.wrapping_add(self.mt_n as u8);
            for (i, part) in cut.enumerate() {
                let seq = i as u8 + 1;
                let mut ies = Vec::new();
                if let To::Port(port) = to {
                    ies.extend_from_slice(&sms::ie_ports16(port, port));
                }
                if of > 1 {
                    ies.extend_from_slice(&sms::ie_concat8(reference, of as u8, seq));
                }
                let Some(mut data) = sms::text_data(part, alphabet, &ies) else {
                    return false;
                };
                if matches!(to, To::Screen) {
                    data.dcs |= sms::DCS_CLASS0;
                }
                let r = Ready {
                    seq,
                    of: of as u8,
                    data,
                };
                self.mt[held + i] = HeldSms::ready(from, &r);
            }
        }
        if of == 1 {
            vout!(self, fx, "NET  sms for {whom} from {}: \"{text}\"", CStr(from));
        } else {
            vout!(
                self,
                fx,
                "NET  sms for {whom} from {} in {of} parts: \"{text}\"",
                CStr(from)
            );
        }
        self.mt_added(fx, of as u32);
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

    /// Drops the head of the queue, which the phone refused, and the rest of its text after it: the phone cannot put
    /// together a text it did not take whole.
    pub(crate) fn mt_drop(&mut self) {
        let rest = self.mt[0].as_ready().map_or(0, |r| r.of.saturating_sub(r.seq));
        self.mt_pop();
        for _ in 0..u32::from(rest).min(self.mt_n) {
            self.mt_pop();
        }
    }

    /// The line for a short message `sub` from the phone through `smsc`. The parts of a longer text get one line, with
    /// the whole text, when the last of them is here.
    pub(crate) fn sms_from_ms(&mut self, fx: &mut Effects, smsc: &[u8], sub: &SmsSubmit) {
        let (to, text) = (CStr(&sub.to), CStr(&sub.text));
        let Some(c) = sub.concat.filter(|c| c.of > 1) else {
            vout!(
                self,
                fx,
                "NET  sms from the phone to {to} via {}: \"{text}\"",
                CStr(smsc)
            );
            return;
        };
        let to = alloc::format!("{to}");
        if !self.mo.is_of(&to, c) {
            self.mo_unfinished(fx);
            self.mo = FromPhone {
                to,
                reference: c.reference,
                parts: alloc::vec![None; usize::from(c.of)],
            };
        }
        self.mo.parts[usize::from(c.seq) - 1] = Some(alloc::format!("{text}"));
        vlog!(self, fx, "VNET msc: SMS-SUBMIT, part {} of {}", c.seq, c.of);
        if self.mo.here() == usize::from(c.of) {
            let whole = core::mem::take(&mut self.mo);
            vout!(
                self,
                fx,
                "NET  sms from the phone to {} via {} in {} parts: \"{}\"",
                whole.to,
                CStr(smsc),
                c.of,
                whole.text()
            );
        }
    }

    /// Holds the delivery report the phone asked for with `sub`, if it did (23.040 s3.2.9), and pages it.
    pub(crate) fn sms_report(&mut self, fx: &mut Effects, sub: &SmsSubmit) {
        if !sub.srr || self.services.is_none() {
            return;
        }
        let at = sms::scts_in(self.seconds(), self.cell.zone_q);
        let Some(slot) = self.mt.get_mut(self.mt_n as usize) else {
            vout!(
                self,
                fx,
                "NET  no delivery report for the phone: the service centre is full"
            );
            return;
        };
        *slot = HeldSms::report(cstr(&sub.to), sub.mr, &at);
        self.mt_added(fx, 1);
    }

    /// The line for a text from the phone that another followed before its last part, if there is one.
    fn mo_unfinished(&mut self, fx: &mut Effects) {
        let t = core::mem::take(&mut self.mo);
        if !t.parts.is_empty() {
            vout!(
                self,
                fx,
                "NET  sms from the phone to {}, {} of its {} parts: \"{}\"",
                t.to,
                t.here(),
                t.parts.len(),
                t.text()
            );
        }
    }
}

/// Whether `text` is all ASCII characters that are a septet each in the default alphabet: held, and sent, as text.
fn is_plain(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_ascii() && matches!(septets(c), Some((None, _))))
}
