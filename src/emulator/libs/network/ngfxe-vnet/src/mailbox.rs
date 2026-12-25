// SPDX-License-Identifier: MPL-2.0

//! **The voice mailbox** (`--net services=on`): [`MAILBOX_NUMBER`], where a call for the phone may be diverted to
//! (`second.rs`), and which the phone calls to listen.
//!
//! | | |
//! |---|---|
//! | a call goes on to the mailbox | its caller leaves a message, up to [`MESSAGES`] |
//! | the phone is told | a short message of the message waiting group (23.038 s4: voicemail, active, not stored) with the count in words; one that says there is none once all are heard |
//! | the phone calls the mailbox | each message, oldest first: two tones, then what the caller leaves; then the mailbox hangs up. With none, two tones twice |
//! | the call ends | the messages that had begun to play are gone |
//!
//! Nobody speaks at the far end, so a caller leaves the tune its number plays when it answers ([`farend::plan`]), at most
//! `MESSAGE_FRAMES` of it. The mailbox keeps the callers' numbers alone, in the services' section.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bts::speech::{ECHO_CUE, FRAMES_PER_S, Plan};
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::sms::Alphabet;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_gsm::ie::{cstr, strcpy};
use ngfxe_gsm::sms::{ADDR_MAX, text_data};
use ngfxe_sounds::Item;

use crate::smsc::Ready;
use crate::{CStr, Call, Effects, HeldSms, Vnet, farend, vout};

/// **\[S\]** The voice mailbox's number, matched as [`farend::ECHO_NUMBER`] is. Without the subscriber's services it is a
/// number like any other.
pub const MAILBOX_NUMBER: &str = "5550103";

/// The messages the mailbox holds \[S\].
pub const MESSAGES: usize = 9;

/// The longest message \[S\]: 10 s.
const MESSAGE_FRAMES: u32 = 10 * FRAMES_PER_S as u32;

/// The quiet after a message, and before the mailbox hangs up: 1 s.
const PAUSE_FRAMES: u32 = FRAMES_PER_S as u32;

/// TP-DCS of the message waiting group (23.038 s4): voicemail, the text not to be stored; with [`WAITING`] there are
/// messages, without it there are none.
const DCS_VOICEMAIL: u8 = 0xC0;

/// Indication active, in [`DCS_VOICEMAIL`].
const WAITING: u8 = 0x08;

/// A number, NUL-terminated.
type Number = [u8; ADDR_MAX + 2];

/// The mailbox's state.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub(crate) struct Mailbox {
    /// Who left each message, the oldest first.
    left: Vec<Number>,
    /// The messages the phone was last told of.
    told: u8,
}

/// Whether `number` is the mailbox's.
fn is_mailbox(number: &[u8]) -> bool {
    let digits: Vec<u8> = cstr(number).iter().copied().filter(u8::is_ascii_digit).collect();
    digits.ends_with(MAILBOX_NUMBER.as_bytes())
}

/// What the caller `from` leaves: its tune; for one that plays none (the echo test, a hidden number), a test pattern.
fn message(from: &[u8]) -> &'static Item {
    match farend::plan(from) {
        Plan::Item { item, .. } => item,
        Plan::Echo | Plan::Silent => &ngfxe_sounds::CALLS_COUNTING_PIPS,
    }
}

/// The frames of `item` the mailbox plays.
fn frames(item: &Item) -> u32 {
    item.frames.first().map_or(0, |f| f.count).min(MESSAGE_FRAMES)
}

impl Mailbox {
    /// What it plays, in order, each with its first frame; then the frame it hangs up at.
    fn programme(&self) -> (Vec<(u32, &'static Item)>, u32) {
        let (mut out, mut at) = (Vec::new(), 0);
        let mut add = |item, pause| {
            out.push((at, item));
            at += frames(item) + pause;
        };
        for from in &self.left {
            add(ECHO_CUE, 0);
            add(message(from), PAUSE_FRAMES);
        }
        if self.left.is_empty() {
            add(ECHO_CUE, PAUSE_FRAMES);
            add(ECHO_CUE, PAUSE_FRAMES);
        }
        (out, at)
    }

    /// Its sound at frame `k` of a call, with the frame of it; `None` in a pause and past the end.
    pub(crate) fn plays(&self, k: u64) -> Option<(&'static Item, u64)> {
        let (list, _) = self.programme();
        let (at, item) = list.into_iter().rfind(|(at, _)| u64::from(*at) <= k)?;
        let k = k - u64::from(at);
        (k < u64::from(frames(item))).then_some((item, k))
    }

    /// The sounds it plays.
    pub(crate) fn sounds(&self) -> impl Iterator<Item = &'static Item> + use<> {
        self.programme().0.into_iter().map(|(_, item)| item)
    }

    /// Its messages, counted in words.
    pub(crate) fn words(&self) -> String {
        count(self.left.len())
    }

    /// The messages that have begun by frame `k` of a call.
    fn heard(&self, k: u64) -> usize {
        let (list, _) = self.programme();
        let begun = list.iter().filter(|(at, _)| u64::from(*at) <= k).count();
        (begun / 2).min(self.left.len())
    }
}

/// `n` new voice messages, in words.
fn count(n: usize) -> String {
    match n {
        0 => "no new voice messages".into(),
        1 => "1 new voice message".into(),
        _ => format!("{n} new voice messages"),
    }
}

impl Vnet {
    /// The mailbox, if `call` is the phone's to it.
    pub(crate) fn mailbox_on(&self, call: &Call) -> Option<&Mailbox> {
        let s = self.services.as_deref()?;
        (!call.mt && is_mailbox(&call.peer)).then_some(&s.mailbox)
    }

    /// The call from `from` went on to `to`: at the mailbox its caller leaves a message.
    pub(crate) fn mailbox_takes(&mut self, fx: &mut Effects, to: &[u8], from: &[u8]) {
        let Some(s) = self.services.as_deref_mut().filter(|_| is_mailbox(to)) else {
            return;
        };
        if s.mailbox.left.len() >= MESSAGES {
            vout!(
                self,
                fx,
                "NET  the voice mailbox is full: {} leaves no message",
                CStr(from)
            );
            return;
        }
        let mut who = [0; ADDR_MAX + 2];
        strcpy(&mut who, cstr(from));
        s.mailbox.left.push(who);
        let n = s.mailbox.left.len();
        vout!(
            self,
            fx,
            "NET  {} leaves a message in the voice mailbox: {}",
            CStr(from),
            count(n)
        );
    }

    /// [`Vnet::call`] ends: what the phone heard of the mailbox is gone.
    pub(crate) fn mailbox_done(&mut self, fx: &mut Effects) {
        let k = self.far_index();
        let Some(heard) = self.mailbox_on(&self.call).map(|m| m.heard(k)) else {
            return;
        };
        if self.call.active_at == 0 || heard == 0 {
            return;
        }
        if let Some(s) = self.services.as_deref_mut() {
            s.mailbox.left.drain(..heard);
            let n = s.mailbox.left.len();
            vout!(self, fx, "NET  the voice mailbox: {heard} heard, {}", count(n));
        }
    }

    /// The mailbox hangs up once it has played all, and tells the phone when the count is another, by a short message
    /// that waits until the service centre holds no other and the phone doesn't talk to the mailbox.
    pub(crate) fn mailbox_tick(&mut self, fx: &mut Effects) {
        if let Some(m) = self.mailbox_on(&self.call) {
            if self.call.state == crate::CallState::Active && self.far_index() >= u64::from(m.programme().1) {
                self.far_hangs_up(fx);
            }
            return;
        }
        let Some(s) = self.services.as_deref_mut() else { return };
        let n = s.mailbox.left.len();
        if usize::from(s.mailbox.told) == n || self.mt_n != 0 {
            return;
        }
        s.mailbox.told = n as u8;
        let mut words = count(n);
        if let Some(c) = words.get_mut(..1) {
            c.make_ascii_uppercase();
        }
        if n != 0 {
            words += &format!(". Call {MAILBOX_NUMBER} to listen.");
        }
        let Some(mut data) = text_data(&words, Alphabet::Gsm7, None) else {
            return;
        };
        data.dcs = DCS_VOICEMAIL | if n == 0 { 0 } else { WAITING };
        let one = Ready { seq: 1, of: 1, data };
        self.mt[0] = HeldSms::ready(MAILBOX_NUMBER.as_bytes(), &one);
        self.mt_n = 1;
        vout!(self, fx, "NET  the phone is told: \"{words}\"");
        if self.page_left == 0 {
            self.page(fx);
        }
    }
}

impl Visit for Mailbox {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut n = self.left.len() as u8;
        v.field("mailbox.count");
        v.u8(&mut n);
        if v.ok() && usize::from(n) > MESSAGES {
            v.fail(ResultCode::ErrFormat, format!("{n} messages in the mailbox"));
            return;
        }
        self.left.resize(usize::from(n), [0; ADDR_MAX + 2]);
        for from in &mut self.left {
            v.field("mailbox.left[i]");
            v.bytes(from);
        }
        v.field("mailbox.told");
        v.u8(&mut self.told);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(s: &str) -> Number {
        let mut n = [0; ADDR_MAX + 2];
        n[..s.len()].copy_from_slice(s.as_bytes());
        n
    }

    #[test]
    fn the_mailbox_plays_each_message_after_two_tones() {
        let m = Mailbox {
            // the tunes "Keypad tones" (6 s) and "Monkeys Spinning Monkeys", which is cut at 10 s
            left: [number("+15551231"), number("+15551238")].to_vec(),
            told: 0,
        };
        let title = |k: u64| m.plays(k).map(|(i, at)| (i.title, at));
        let cue = ECHO_CUE.title;
        assert_eq!(title(0), Some((cue, 0)));
        assert_eq!(title(49), Some((cue, 49)));
        assert_eq!(title(50), Some((message(b"1").title, 0)));
        assert_eq!(title(349), Some((message(b"1").title, 299)));
        assert_eq!(title(350), None, "the pause");
        assert_eq!(title(400), Some((cue, 0)));
        assert_eq!(title(949), Some((message(b"8").title, 499)));
        assert_eq!(title(950), None);
        assert_eq!(m.programme().1, 1000);
        assert_eq!([49, 50, 449, 450].map(|k| m.heard(k)), [0, 1, 1, 2]);
    }

    #[test]
    fn an_empty_mailbox_plays_the_tones_twice() {
        let m = Mailbox::default();
        assert_eq!(m.sounds().count(), 2);
        assert_eq!((m.programme().1, m.heard(1000)), (200, 0));
    }

    #[test]
    fn the_mailbox_goes_by_its_number_with_or_without_the_country_code() {
        assert!(is_mailbox(b"5550103\0") && is_mailbox(b"+15550103\0"));
        assert!(!is_mailbox(b"5550102\0") && !is_mailbox(b"\0"));
    }
}
