// SPDX-License-Identifier: MPL-2.0

//! The subscriber's services: diverts, call waiting, barring, the operator's service code and the network's own
//! messages, each as a phone asks (24.080's components) and reads the answer.

use super::*;

use ngfxe_gsm::ss::{self, Ber, Component, UssdData, code, error, op};

/// CM SERVICE REQUEST, type 8: supplementary service activation.
const CSR: [u8; 16] = [
    0x05, 0x24, 0x78, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
];
/// PAGING RESPONSE.
pub(crate) const PR: [u8; 16] = [
    0x06, 0x27, 0x07, 0x03, 0x33, 0x19, 0xA2, 0x08, 0x09, 0x10, 0x10, 0x10, 0x32, 0x54, 0x76, 0x98,
];
/// +15551234 as an AddressString.
pub(crate) const NUMBER: [u8; 6] = [0x91, 0x51, 0x55, 0x21, 0x43, 0xFF];
/// Speech, as a request names it.
const SPEECH: [u8; 3] = [0x83, 0x01, 0x11];

fn network() -> T {
    let mut t = T::with(&NetConfig {
        lines: Lines {
            trace: false,
            host: true,
        },
        ..NetConfig::new(
            VnetCell {
                services: true,
                ..VnetCell::default()
            },
            26_000_000,
        )
    });
    t.register_ms(false, true);
    t
}

/// A phone's side of the dialogues, with the frame its next access goes in.
pub(crate) struct Phone {
    pub(crate) t: T,
    pub(crate) rach: u32,
    pub(crate) fn_: u32,
    /// The phone's flag on the transaction last asked on: 8 on one the network began (24.007 s11.2.3.1.3).
    pub(crate) flag: u8,
}

impl Phone {
    pub(crate) fn new() -> Phone {
        Phone {
            t: network(),
            rach: 51 * 43 + 5,
            fn_: 0,
            flag: 0,
        }
    }

    /// `l3` on the main link, in as many segments as it takes.
    pub(crate) fn say(&mut self, l3: &[u8]) {
        let last = l3.len().div_ceil(20) - 1;
        for (i, part) in l3.chunks(20).enumerate() {
            let mut f = [0x2Bu8; 23];
            f[0] = 0x01;
            f[1] = (self.t.ms[0].vr << 5) | (self.t.ms[0].vs << 1);
            f[2] = ((part.len() as u8) << 2) | if i < last { 0x02 } else { 0 } | 0x01;
            f[3..3 + part.len()].copy_from_slice(part);
            let (ch, tn) = (self.t.ch, self.t.tn);
            self.t.ul(ch, tn, 0, self.fn_ + 15, &f);
            self.t.ms[0].vs = (self.t.ms[0].vs + 1) & 7;
        }
    }

    pub(crate) fn hear(&mut self) -> Vec<u8> {
        self.t.ms_wait(0, &mut self.fn_).unwrap()
    }

    /// The access for a service, accepted.
    pub(crate) fn connect(&mut self) {
        self.t.ms_access(0xE0, self.rach, &CSR, &mut self.fn_);
        self.rach += 51 * 40;
        assert_eq!(self.hear(), [0x05, 0x21], "CM SERVICE ACCEPT");
    }

    /// The CHANNEL RELEASE and the phone's DISC; the channel is free.
    pub(crate) fn released(&mut self) {
        assert_eq!(self.hear(), [0x06, 0x0D, 0x00], "CHANNEL RELEASE");
        self.t.ms_send(0, 0x53, &[], self.fn_ + 15);
        let mut b = [0u8; 23];
        self.fn_ += 51;
        self.t.dl(UmChan::Sdcch, 1, 0, self.fn_, &mut b);
        assert!(!self.t.n.ded.iter().any(|d| d.active));
    }

    /// REGISTER with the invoke 5 of `what`, whose parameter is `arg`.
    pub(crate) fn register(&mut self, what: u8, arg: &[u8]) {
        let mut b = Ber::default();
        b.raw(arg);
        let b = b.invoke(5, None, what);
        let mut m = [0u8; 251];
        let n = ss::message(0, 0x3B, b.done().unwrap(), &mut m);
        self.say(&[&m[..n], &[0x7F, 0x01, 0x00]].concat());
    }

    /// The result of invoke `id` with `arg`, in FACILITY.
    pub(crate) fn reply(&mut self, id: u8, what: u8, arg: &[u8]) {
        let mut b = Ber::default();
        b.raw(arg);
        let b = b.result(id, what);
        let mut m = [0u8; 251];
        let n = ss::message(self.flag, 0x3A, b.done().unwrap(), &mut m);
        self.say(&m[..n]);
    }

    /// A whole request of `what` about the elements `about`: RELEASE COMPLETE's component, and the channel released.
    fn ask(&mut self, what: u8, about: &[u8]) -> Vec<u8> {
        self.connect();
        self.register(what, &sequence(about));
        let l3 = self.hear();
        assert_eq!(l3[..2], [0x8B, 0x2A], "RELEASE COMPLETE");
        let f = ss::facility_of(&l3).unwrap().to_vec();
        self.released();
        f
    }

    /// [`Phone::ask`]'s result: what follows the operation's code.
    pub(crate) fn result(&mut self, what: u8, about: &[u8]) -> Vec<u8> {
        let f = self.ask(what, about);
        match ss::component(&f) {
            Some(Component::Result { id: 5, arg }) => arg.to_vec(),
            c => panic!("{c:?}"),
        }
    }

    /// [`Phone::ask`]'s error.
    fn error(&mut self, what: u8, about: &[u8]) -> u8 {
        let f = self.ask(what, about);
        match ss::component(&f) {
            Some(Component::Error { id: 5, code }) => code,
            c => panic!("{c:?}"),
        }
    }

    /// The network's own request in the message it sends next: its message type, number, operation and parameter.
    pub(crate) fn asked(&mut self) -> (u8, u8, u8, Vec<u8>) {
        let l3 = self.hear();
        assert_eq!(l3[0] & 0x0F, 0x0B, "{l3:02X?}");
        self.flag = (l3[0] >> 4) ^ 8;
        match ss::component(ss::facility_of(&l3).unwrap()) {
            Some(Component::Invoke { id, op, arg }) => (l3[1], id, op, arg.to_vec()),
            c => panic!("{c:?}"),
        }
    }

    /// Answers the network's request for a password.
    pub(crate) fn password(&mut self, guidance: u8, digits: &[u8; 4]) {
        let (ty, id, what, arg) = self.asked();
        assert_eq!((ty, what), (0x3A, op::GET_PASSWORD));
        assert_eq!(arg, [0x0A, 0x01, guidance]);
        self.reply(id, what, &[&[0x12, 0x04][..], digits].concat());
    }

    /// RELEASE COMPLETE's component as the end of a dialogue, and the channel released.
    pub(crate) fn end(&mut self) -> Vec<u8> {
        let l3 = self.hear();
        assert_eq!(l3[1], 0x2A, "RELEASE COMPLETE");
        let f = ss::facility_of(&l3).unwrap_or_default().to_vec();
        self.released();
        f
    }
}

pub(crate) fn sequence(v: &[u8]) -> Vec<u8> {
    [&[0x30, v.len() as u8][..], v].concat()
}

/// SS-ForBS-Code, or RegisterSS-Arg without a number: the service, then `more`.
pub(crate) fn about(c: u8, more: &[u8]) -> Vec<u8> {
    [&[0x04, 0x01, c][..], more].concat()
}

/// A text as the parameter of a service code.
fn text(s: &str) -> Vec<u8> {
    let mut b = Ber::default();
    UssdData::of(s).write(&mut b);
    b.done().unwrap().to_vec()
}

fn text_of(arg: &[u8]) -> String {
    let mut out = [0u8; ss::USSD_UTF8];
    let n = ss::ussd_text(arg, &mut out).unwrap();
    String::from_utf8(out[..n as usize].to_vec()).unwrap()
}

/// The section saved, loaded into a twin and saved again; and `net` beside it.
pub(crate) fn both_round_trip(t: &mut T) {
    let mut twin = Vnet::new(&NetConfig::new(t.n.cell, 26_000_000));
    round_trip_bytes(
        ngfxe_vnet::services::SECTION.name,
        t.n.services.as_deref_mut().unwrap(),
        twin.services.as_deref_mut().unwrap(),
    );
    roundtrip(t);
}

/// A snapshot saved before the network had the services holds no section of theirs: restored, they are a new network's,
/// whatever the running one kept.
#[test]
fn a_snapshot_without_them_restores_with_none_set() {
    let mut p = Phone::new();
    let divert = [&about(code::CFU, &SPEECH)[..], &[0x84, 0x06], &NUMBER].concat();
    p.result(op::REGISTER_SS, &divert);
    let new = Vnet::new(&NetConfig::new(p.t.n.cell, 26_000_000));
    assert!(p.t.n.services.is_some() && p.t.n.services != new.services);
    let net = ngfxe_vnet::SECTION.name;
    let before = ngfxe_emu_state::save(net, &mut T::fresh(None).n).unwrap();
    ngfxe_emu_state::load(net, &mut p.t.n, &before).unwrap();
    assert!(p.t.n.services == new.services);
}

/// Without the option the request is refused, as it was: 24.008's cause 32.
#[test]
fn without_the_option_the_request_is_refused() {
    let mut t = T::fresh(None);
    t.register_ms(false, true);
    let mut fn_ = 0;
    t.ms_access(0xE0, 51 * 43 + 5, &CSR, &mut fn_);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap(), [0x05, 0x22, 32]);
    assert_eq!(t.ms_wait(0, &mut fn_).unwrap(), [0x06, 0x0D, 0x00]);
}

/// A divert through its life: none, set for speech, asked, off, on, cancelled.
#[test]
fn a_divert_is_set_asked_and_cancelled() {
    let mut p = Phone::new();
    let speech = about(code::CFU, &SPEECH);
    assert_eq!(p.result(op::INTERROGATE_SS, &speech), [0x80, 0x01, 0x04], "none");
    assert_eq!(
        p.error(op::ACTIVATE_SS, &speech),
        error::SS_ERROR_STATUS,
        "no number yet"
    );
    assert_eq!(
        p.error(op::REGISTER_SS, &speech),
        error::DATA_MISSING,
        "no number given"
    );

    let feature = |status: u8| {
        let f = [&[0x83, 0x01, 0x10, 0x84, 0x01, status, 0x85, 0x06][..], &NUMBER].concat();
        sequence(&f)
    };
    let info = |status: u8| {
        let i = [about(code::CFU, &[]), sequence(&feature(status))].concat();
        [&[0xA0, i.len() as u8][..], &i].concat()
    };
    let with_number = [&speech[..], &[0x84, 0x06], &NUMBER].concat();
    assert_eq!(p.result(op::REGISTER_SS, &with_number), info(0x07));
    let list = |status: u8| {
        let f = feature(status);
        [&[0xA3, f.len() as u8][..], &f].concat()
    };
    assert_eq!(p.result(op::INTERROGATE_SS, &speech), list(0x07), "registered and on");
    assert_eq!(
        p.result(op::INTERROGATE_SS, &about(code::CFU, &[])),
        list(0x07),
        "for every group kept"
    );
    assert_eq!(p.result(op::DEACTIVATE_SS, &speech), info(0x06));
    assert_eq!(p.result(op::INTERROGATE_SS, &speech), list(0x06), "the number stays");
    assert_eq!(p.result(op::ACTIVATE_SS, &speech), info(0x07));
    both_round_trip(&mut p.t);
    p.result(op::ERASE_SS, &about(code::ALL_DIVERTS, &[]));
    assert_eq!(p.result(op::INTERROGATE_SS, &speech), [0x80, 0x01, 0x04]);
}

/// *If not answered* keeps its seconds, and a request for every divert at once sets the four.
#[test]
fn no_answer_keeps_its_wait_and_all_diverts_set_four() {
    let mut p = Phone::new();
    let nry = [
        &about(code::CFNRY, &SPEECH)[..],
        &[0x84, 0x06],
        &NUMBER,
        &[0x85, 0x01, 15],
    ]
    .concat();
    p.result(op::REGISTER_SS, &nry);
    let kept = p.result(op::INTERROGATE_SS, &about(code::CFNRY, &SPEECH));
    assert_eq!(kept[kept.len() - 3..], [0x87, 0x01, 15]);
    let all = [&about(code::ALL_DIVERTS, &[])[..], &[0x84, 0x06], &NUMBER].concat();
    assert_eq!(p.result(op::REGISTER_SS, &all)[2..5], [0x04, 0x01, code::CFU]);
    for c in [code::CFU, code::CFB, code::CFNRY, code::CFNRC] {
        let r = p.result(op::INTERROGATE_SS, &about(c, &[]));
        assert_eq!(r[0], 0xA3);
        assert_eq!(
            r.windows(6).filter(|w| *w == NUMBER).count(),
            4,
            "speech, fax and both data groups"
        );
    }
    assert_eq!(
        p.error(op::INTERROGATE_SS, &about(code::ALL_DIVERTS, &[])),
        error::ILLEGAL_SS_OPERATION
    );
    assert_eq!(
        p.error(
            op::REGISTER_SS,
            &[&about(code::CFU, &[0x83, 0x01, 0x21])[..], &[0x84, 0x06], &NUMBER].concat()
        ),
        error::ILLEGAL_SS_OPERATION,
        "a text message is not diverted"
    );
}

/// Call waiting is on at first; off and on for the group asked; numbers shown are only asked for.
#[test]
fn call_waiting_and_the_numbers_shown() {
    let mut p = Phone::new();
    let cw = about(code::CW, &SPEECH);
    assert_eq!(p.result(op::INTERROGATE_SS, &cw), [0xA2, 0x03, 0x83, 0x01, 0x10]);
    assert_eq!(
        p.result(op::DEACTIVATE_SS, &cw),
        [
            0xA3, 0x0B, 0x04, 0x01, 0x41, 0x84, 0x01, 0x04, 0x30, 0x03, 0x83, 0x01, 0x10
        ]
    );
    assert_eq!(p.result(op::INTERROGATE_SS, &cw), [0x80, 0x01, 0x04]);
    assert_eq!(p.result(op::ACTIVATE_SS, &cw)[5..8], [0x84, 0x01, 0x05]);
    assert_eq!(p.error(op::REGISTER_SS, &cw), error::ILLEGAL_SS_OPERATION);
    assert_eq!(
        p.result(op::INTERROGATE_SS, &about(code::CLIP, &[])),
        [0x80, 0x01, 0x05]
    );
    assert_eq!(
        p.result(op::INTERROGATE_SS, &about(code::CLIR, &[])),
        [0xA4, 0x06, 0x04, 0x01, 0x05, 0x0A, 0x01, 0x02]
    );
    assert_eq!(
        p.error(op::INTERROGATE_SS, &about(0x44, &[])),
        error::FACILITY_NOT_SUPPORTED
    );
}

/// A barring goes on only with the right password, which the phone can change.
#[test]
fn a_barring_wants_the_password() {
    let mut p = Phone::new();
    let baoc = about(code::BAOC, &SPEECH);
    for (given, right) in [(b"9999", false), (b"0000", true)] {
        p.connect();
        p.register(op::ACTIVATE_SS, &sequence(&baoc));
        p.password(0, given);
        both_round_trip(&mut p.t);
        let f = p.end();
        match ss::component(&f) {
            Some(Component::Error { id: 5, code }) if !right => assert_eq!(code, error::NEGATIVE_PW_CHECK),
            Some(Component::Result { id: 5, arg }) if right => {
                assert_eq!(arg[..5], [0xA1, 0x0D, 0x04, 0x01, 0x92]);
            }
            c => panic!("{c:?}"),
        }
    }
    assert_eq!(p.result(op::INTERROGATE_SS, &baoc), [0xA2, 0x03, 0x83, 0x01, 0x10]);

    p.connect();
    p.register(op::REGISTER_PASSWORD, &[0x04, 0x01, code::ALL_BARRING]);
    p.password(0, b"0000");
    p.password(1, b"2580");
    p.password(2, b"2580");
    let f = p.end();
    assert_eq!(
        ss::component(&f),
        Some(Component::Result {
            id: 5,
            arg: b"\x12\x042580"
        })
    );
    p.connect();
    p.register(op::DEACTIVATE_SS, &sequence(&baoc));
    p.password(0, b"2580");
    p.end();
    assert_eq!(p.result(op::INTERROGATE_SS, &baoc), [0x80, 0x01, 0x04]);
}

/// `*100#` opens the operator's menu; a choice ends it with a text; another code is answered with a text.
#[test]
fn the_operator_s_code_opens_its_menu() {
    let mut p = Phone::new();
    p.connect();
    p.register(op::PROCESS_USSD, &text("*100#"));
    let (ty, id, what, arg) = p.asked();
    assert_eq!((ty, what), (0x3A, op::USSD_REQUEST));
    assert_eq!(text_of(&arg), "ngfxe\n1 Date and time\n2 Call me back");
    both_round_trip(&mut p.t);
    p.reply(id, what, &text("1"));
    let f = p.end();
    let Some(Component::Result { id: 5, arg }) = ss::component(&f) else {
        panic!("{f:02X?}")
    };
    assert!(text_of(arg).starts_with("01.01.2026 "), "{}", text_of(arg));

    p.connect();
    p.register(op::PROCESS_USSD, &text("*123#"));
    let f = p.end();
    let Some(Component::Result { id: 5, arg }) = ss::component(&f) else {
        panic!("{f:02X?}")
    };
    assert_eq!(text_of(arg), "This service code is not in use.");
}

/// The menu's *Call me back* rings the phone a few seconds later.
#[test]
fn call_me_back_calls() {
    let mut p = Phone::new();
    p.connect();
    p.register(op::PROCESS_USSD, &text("*100#"));
    let (_, id, what, _) = p.asked();
    p.reply(id, what, &text("2"));
    p.end();
    let now = p.t.n.now;
    p.t.n.pump(&mut p.t.fx, 1);
    assert_eq!(p.t.n.call.state, CallState::Null, "not at once");
    p.t.n.now = now + 9 * 26_000_000;
    p.t.n.pump(&mut p.t.fx, 2);
    assert_eq!(p.t.n.call.state, CallState::MtPaging);
    assert_eq!(cstr(&p.t.n.call.peer), b"100");
}

/// The network's own message pages the phone; a question's answer comes back; unanswered, the page drops it.
#[test]
fn the_network_starts_a_message() {
    let mut p = Phone::new();
    assert!(p.t.n.ussd_to_ms(&mut p.t.fx, "Shall we?", true));
    assert!(!p.t.n.ussd_to_ms(&mut p.t.fx, "Another", false), "one at a time");
    assert_ne!(p.t.n.page_left, 0);
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    p.rach += 51 * 40;
    let (ty, id, what, arg) = p.asked();
    assert_eq!((ty, p.flag), (0x3B, 8), "REGISTER on the network's own transaction");
    assert_eq!((what, text_of(&arg).as_str()), (op::USSD_REQUEST, "Shall we?"));
    p.reply(id, what, &text("Yes"));
    assert!(p.end().is_empty());

    assert!(p.t.n.ussd_to_ms(&mut p.t.fx, "Hello", false));
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    let (_, id, what, _) = p.asked();
    assert_eq!(what, op::USSD_NOTIFY);
    p.reply(id, what, &[]);
    assert!(p.end().is_empty());

    assert!(p.t.n.ussd_to_ms(&mut p.t.fx, "Nobody", false));
    let (mut b, mut f) = ([0u8; 23], 51 * 400 + 36);
    while p.t.n.page_left != 0 {
        p.t.dl(UmChan::Ccch, 0, 6, f, &mut b);
        f += 51;
    }
    assert!(
        p.t.n.ussd_to_ms(&mut p.t.fx, "The next", false),
        "the last one is dropped"
    );
}

/// A phone that does not answer the network's question loses the dialogue, not the network.
#[test]
fn an_unanswered_question_ends() {
    let mut p = Phone::new();
    p.connect();
    p.register(op::PROCESS_USSD, &text("*100#"));
    p.asked();
    p.t.n.now += 181 * 26_000_000;
    p.t.n.pump(&mut p.t.fx, 1);
    assert!(p.end().is_empty());
    assert_eq!(p.result(op::INTERROGATE_SS, &about(code::CW, &SPEECH))[0], 0xA2);
}

/// Beside a call: a request is accepted and answered on the call's channel, the call stays up, and a dialogue still
/// open as the call ends keeps the channel until it is over.
#[test]
fn a_request_beside_a_call() {
    let mut p = Phone::new();
    assert!(p.t.n.call_to_ms(&mut p.t.fx, b"+15551234"));
    p.t.ms_access(0x80, p.rach, &PR, &mut p.fn_);
    let _setup = p.hear();
    p.t.ms_i(0, &[0x83, 0x08], p.fn_ + 15);
    let mut f = p.fn_;
    p.t.ms_assignment(&mut f);
    p.fn_ = f;
    p.t.ms_i(0, &[0x83, 0x01], f);
    p.t.ms_i(0, &[0x83, 0x47], f);
    assert_eq!(p.hear(), [0x03, 0x0F]);

    p.say(&CSR);
    assert_eq!(p.hear(), [0x05, 0x21], "CM SERVICE ACCEPT");
    p.register(op::PROCESS_USSD, &text("*100#"));
    let (_, id, what, _) = p.asked();
    assert_eq!(p.t.n.call.state, CallState::Active);
    p.t.n.call_hangup(&mut p.t.fx);
    assert_eq!(p.hear()[..2], [0x03, 0x25], "DISCONNECT");
    p.t.ms_i(0, &[0x83, 0x2D], p.fn_);
    assert_eq!(p.hear(), [0x03, 0x2A]);
    assert_eq!(p.t.n.call.state, CallState::Null);
    // the next word is the dialogue's, not a CHANNEL RELEASE
    p.reply(id, what, &text("9"));
    let l3 = p.hear();
    assert_eq!(l3[..2], [0x8B, 0x2A]);
    assert_eq!(p.hear(), [0x06, 0x0D, 0x00]);
}

/// A second REGISTER in a dialogue is turned away, and what is not a request ends at once.
#[test]
fn one_dialogue_at_a_time_and_nonsense_ends() {
    let mut p = Phone::new();
    p.connect();
    p.register(op::PROCESS_USSD, &text("*100#"));
    p.asked();
    p.say(&[0x1B, 0x3B, 0x1C, 0x00]);
    assert_eq!(p.hear(), [0x9B, 0x2A]);
    p.say(&[0x0B, 0x2A]); // the phone gives up
    p.released();

    p.connect();
    p.say(&[0x0B, 0x3B, 0x1C, 0x02, 0xA1, 0x00]);
    assert!(p.end().is_empty());
    let f = p.ask(99, &[]);
    assert_eq!(ss::component(&f), Some(Component::Reject));
}
