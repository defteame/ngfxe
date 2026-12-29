// SPDX-License-Identifier: MPL-2.0

//! Short messages beside a call, both ways, on the call's slow channel (24.011 §2.2: the SACCH where there is a traffic
//! channel). The call goes on, and so do SI5 and SI6.

use super::messages::delivered;
use super::second::{CSR_CALL, PR};
use super::services::Phone;
use super::*;

/// The phone and its slow channel, in a call from +15551234.
struct Beside {
    p: Phone,
    /// The System Information the next one must be.
    si: u8,
    /// Whether the last block was a short message's.
    short: bool,
}

impl Beside {
    fn new() -> Beside {
        let mut p = Phone::new();
        p.in_a_call();
        p.t.lines();
        Beside {
            p,
            si: 0x1D,
            short: false,
        }
    }

    fn text(&mut self, text: &str) {
        assert!(self.p.t.n.sms_to_ms(&mut self.p.t.fx, b"+15551234", text));
        assert_eq!(self.p.t.n.page_left, 0, "it needs no page");
    }

    /// The SACCH's next downlink block without its layer-1 header: SI5 and SI6 by turns, at most one frame of the short
    /// messages between two of them.
    fn block(&mut self) -> [u8; 21] {
        self.p.fn_ += 104;
        let mut b = [0u8; 23];
        assert!(self.p.t.dl(UmChan::Sacch, 2, 0, self.p.fn_, &mut b));
        assert_eq!(b[..2], [0x05, 0x00]);
        if b[2] >> 2 & 7 == 3 {
            assert!(!self.short, "two frames without System Information between them");
            self.short = true;
        } else {
            assert_eq!((b[2], b[3], b[6]), (0x03, 0x03, self.si));
            self.si ^= 0x1D ^ 0x1E;
            self.short = false;
        }
        b[2..].try_into().unwrap()
    }

    /// A frame of the phone's on SAPI 3.
    fn frame(&mut self, ctl: u8, info: &[u8], more: bool) {
        let mut f = [0x2Bu8; 23];
        f[..5].copy_from_slice(&[
            0x05,
            0x00,
            0x0D,
            ctl,
            (info.len() as u8) << 2 | u8::from(more) << 1 | 0x01,
        ]);
        f[5..5 + info.len()].copy_from_slice(info);
        self.p.t.ul(UmChan::Sacch, 2, 0, self.p.fn_ + 50, &f);
    }

    /// The network's SABM on SAPI 3 comes, and is answered.
    fn link(&mut self) {
        while self.block()[1] != 0x3F {}
        self.p.t.ms[1] = MsLink::new();
        self.frame(0x73, &[], false);
    }

    /// The network's next message on SAPI 3, each of its frames acknowledged; `None` if none comes in ten blocks.
    fn hear(&mut self) -> Option<Vec<u8>> {
        let mut l3 = Vec::new();
        let mut quiet = 0;
        while quiet < 10 {
            let b = self.block();
            quiet += 1;
            if b[0] >> 2 & 7 != 3 || b[1] & 0x01 != 0 {
                continue;
            }
            quiet = 0;
            let link = &mut self.p.t.ms[1];
            assert_eq!(b[1] >> 1 & 7, link.vr, "N(S) = our V(R)");
            link.vr = (link.vr + 1) & 7;
            let rr = link.vr << 5 | 0x01;
            l3.extend_from_slice(&b[3..3 + usize::from(b[2] >> 2)]);
            self.frame(rr, &[], false);
            if b[2] & 0x02 == 0 {
                return Some(l3);
            }
        }
        None
    }

    /// A message of the phone's on SAPI 3, in as many frames as it takes.
    fn say(&mut self, l3: &[u8]) {
        let last = l3.len().div_ceil(18) - 1;
        for (i, part) in l3.chunks(18).enumerate() {
            let link = &mut self.p.t.ms[1];
            let ctl = link.vr << 5 | link.vs << 1;
            link.vs = (link.vs + 1) & 7;
            self.frame(ctl, part, i < last);
            self.block();
            self.block();
        }
    }

    /// The network's CP-DATA on its transaction `ti`, acknowledged: the text, and what answers it.
    fn takes(&mut self, ti: u8) -> (String, u8) {
        let l3 = self.hear().expect("CP-DATA");
        assert_eq!((l3[0], l3[1], l3[3]), (ti << 4 | 0x09, 0x01, 0x01), "RP-DATA");
        self.say(&[ti << 4 | 0x89, 0x04]);
        let at = usize::from(l3[5]) + 8;
        (delivered(&l3[at..]).0, l3[4])
    }

    /// RP-ACK, or RP-ERROR with `cause`, on the transaction `ti` for the reference `mr`.
    fn answers(&mut self, ti: u8, mr: u8, cause: Option<u8>) {
        match cause {
            None => self.say(&[ti << 4 | 0x89, 0x01, 0x02, 0x02, mr]),
            Some(c) => self.say(&[ti << 4 | 0x89, 0x01, 0x04, 0x04, mr, 0x01, c]),
        }
    }

    /// One text on the transaction `ti`, taken whole.
    fn takes_whole(&mut self, ti: u8) -> String {
        let (text, mr) = self.takes(ti);
        self.answers(ti, mr, None);
        assert_eq!(self.hear().unwrap(), [ti << 4 | 0x09, 0x04], "CP-ACK");
        text
    }

    /// CM SERVICE REQUEST for a short message, on the call's main link.
    fn asks(&mut self) {
        let mut m = CSR_CALL;
        m[2] = 0x74;
        self.p.say(&m);
    }

    /// The phone establishes SAPI 3 itself, where no short message was on the channel before.
    fn links(&mut self) {
        self.frame(0x3F, &[], false);
        while self.block()[1] != 0x73 {}
        self.p.t.ms[1] = MsLink::new();
    }

    /// The network accepts the request for a short message.
    fn accepted(&mut self) {
        assert_eq!(self.p.hear(), [0x05, 0x21], "CM SERVICE ACCEPT");
    }

    /// The text `Hi` for 12, through the service centre.
    fn sends(&mut self) {
        let tpdu = [0x01, 0x00, 0x02, 0x81, 0x21, 0x00, 0x00, 0x02, 0xC8, 0x34];
        let mut m = vec![0x09, 0x01, tpdu.len() as u8 + 10, 0x00, 0x2A, 0x00];
        m.extend_from_slice(&[0x05, 0x91, 0x51, 0x55, 0x10, 0x00, tpdu.len() as u8]);
        m.extend_from_slice(&tpdu);
        self.say(&m);
        assert_eq!(self.hear().unwrap(), [0x89, 0x04], "CP-ACK");
        assert_eq!(self.hear().unwrap(), [0x89, 0x01, 0x02, 0x03, 0x2A], "RP-ACK");
        self.say(&[0x09, 0x04]);
    }

    /// The call is up, no word of the network's has come on its main link, and no short message is under way.
    fn call_goes_on(&mut self) {
        assert_eq!(self.p.t.n.call.state, CallState::Active);
        assert!(self.p.hear().is_empty(), "nothing on the main link");
        assert!(self.hear().is_none(), "nor on the slow channel");
        let d = self.p.t.n.ded.iter().find(|d| d.active).unwrap();
        assert_eq!(d.sms, ngfxe_vnet::SmsState::Idle);
    }

    /// The phone hangs up; the RELEASE's answer.
    fn hangs_up(&mut self) {
        self.p.cc(8, 0x25, &[0x02, 0xE0, 0x90]);
        self.p.t.waits(250);
        assert_eq!(self.p.hear(), [0x03, 0x2D], "RELEASE");
        self.p.cc(8, 0x2A, &[]);
        assert_eq!(self.p.t.n.call.state, CallState::Null);
    }

    fn released(&mut self) {
        assert_eq!(self.p.hear(), [0x06, 0x0D, 0x00], "CHANNEL RELEASE");
    }
}

/// Texts come during a call, a long one's parts one after the other, and the call goes on; the link is there for the
/// next one. A save in the middle goes on. The end of the call releases the channel.
#[test]
fn texts_come_beside_a_call() {
    let mut b = Beside::new();
    b.text("Hi");
    b.link();
    assert_eq!(b.takes_whole(0), "Hi");
    assert!(
        b.p.t
            .lines()
            .contains(&"NET  sms delivered to the phone (from +15551234)".to_string())
    );
    b.call_goes_on();
    let long = "a".repeat(200);
    b.text(&long);
    let (first, mr) = b.takes(0);
    services::both_round_trip(&mut b.p.t);
    b.answers(0, mr, None);
    assert_eq!(b.hear().unwrap(), [0x09, 0x04]);
    assert_eq!(first + &b.takes_whole(1), long);
    b.call_goes_on();
    assert_eq!((b.p.t.n.mt_n, b.p.t.n.n_sms_mt), (0, 3));
    b.hangs_up();
    b.released();
}

/// A text sent before the call is up, while the phone rings, comes when it is.
#[test]
fn a_text_held_while_the_phone_rings_comes_when_it_is_answered() {
    let mut p = Phone::new();
    p.called_by(b"+15551234");
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    p.hear();
    p.cc(8, 0x08, &[]);
    let mut f = p.fn_;
    p.t.ms_assignment(&mut f);
    p.fn_ = f;
    p.cc(8, 0x01, &[]);
    let mut b = Beside {
        p,
        si: 0x1D,
        short: false,
    };
    b.text("Hi");
    assert!(b.hear().is_none(), "not while it rings");
    b.p.cc(8, 0x07, &[]);
    assert_eq!(b.p.hear(), [0x03, 0x0F], "CONNECT ACKNOWLEDGE");
    b.link();
    assert_eq!(b.takes_whole(0), "Hi");
    b.call_goes_on();
}

/// The phone sends a text during a call. One asked for while another comes waits for its end; where that takes too
/// long it is accepted all the same, and the text for the phone stays held.
#[test]
fn the_phone_sends_a_text_beside_a_call() {
    let mut b = Beside::new();
    b.asks();
    b.accepted();
    b.links();
    b.sends();
    b.call_goes_on();
    b.text("Hi");
    let (_, mr) = b.takes(0);
    b.asks();
    assert!(b.p.hear().is_empty(), "the text first");
    b.answers(0, mr, None);
    assert_eq!(b.hear().unwrap(), [0x09, 0x04]);
    b.accepted();
    b.sends();
    b.call_goes_on();
    assert_eq!((b.p.t.n.n_sms_mo, b.p.t.n.n_sms_mt), (2, 1));

    b.text("Two");
    b.takes(0);
    b.asks();
    for _ in 0..22 {
        b.block();
    }
    b.accepted();
    b.sends();
    assert_eq!(b.p.t.n.n_sms_mo, 3);
    assert_eq!(b.takes_whole(0), "Two", "again");
    b.call_goes_on();
}

/// The call ends while a text is on its way: the channel stays until the phone has it.
#[test]
fn a_text_outlasts_its_call() {
    let mut b = Beside::new();
    b.text("Hi");
    b.link();
    let (_, mr) = b.takes(0);
    b.hangs_up();
    assert!(b.p.hear().is_empty(), "no CHANNEL RELEASE yet");
    b.answers(0, mr, None);
    assert_eq!(b.hear().unwrap(), [0x09, 0x04]);
    b.released();
    assert_eq!(b.p.t.n.n_sms_mt, 1);
}

/// A phone without room refuses a text beside a call as it does without one: it is kept, and the call goes on. One that
/// never answers on the slow channel loses neither: the text is given up after 45 s and held until the call is over.
#[test]
fn a_text_that_fails_beside_a_call_leaves_the_call_up() {
    let mut b = Beside::new();
    b.text("Hi");
    b.link();
    let (_, mr) = b.takes(0);
    b.answers(0, mr, Some(22));
    assert_eq!(b.hear().unwrap(), [0x09, 0x04], "CP-ACK");
    b.call_goes_on();
    assert_eq!((b.p.t.n.mt_n, b.p.t.n.sc_retry_at != 0), (1, true));

    let mut b = Beside::new();
    b.text("Hi");
    for _ in 0..100 {
        b.block();
    }
    b.call_goes_on();
    assert_eq!(b.p.t.n.mt_n, 1);
    b.hangs_up();
    b.released();
    b.p.t.ms_send(0, 0x53, &[], b.p.fn_ + 4);
    for _ in 0..4 {
        b.p.fn_ += 4;
        let _ = b.p.t.dl(UmChan::Facch, 2, 0, b.p.fn_, &mut [0; 23]);
    }
    assert_eq!((b.p.t.n.mt_n, b.p.t.n.page_left), (1, PAGE_TRIES), "paged for it now");
}
