// SPDX-License-Identifier: MPL-2.0

//! The subscriber's services (`--net services=on`; 3GPP TS 24.080, 23.011): what a phone's menus and service codes
//! ask the network for without a call. Without the option the network refuses the request (CM SERVICE REJECT).
//!
//! | asked for | kept | answered |
//! |---|---|---|
//! | call divert (24.082): all calls, busy, no answer, not reachable | a number and whether it is on, for each basic service group; the wait before *no answer* | registered, erased, on, off, asked |
//! | call waiting (24.083) | on or off for each group | on, off, asked |
//! | call barring (24.088): five kinds | on or off for each group; the password, `0000` at first | on and off after the password, asked; a new password |
//! | the numbers shown (24.081) | nothing: the caller's is shown, the phone's is sent unless a call hides it | asked |
//! | a service code (24.090) | the operator's own menu, [`MENU`] | a text, or a question the phone answers |
//!
//! The network also starts a dialogue itself: a service message ([`Vnet::ussd_to_ms`]), a text or a question, and a
//! position request ([`crate::position`]).
//!
//! **One dialogue at a time** (`Dialogue`), as 24.090 has it: on a connection of its own (CM service type 8, or a
//! page), or beside a call or a text on theirs, whose end leaves the connection up until the dialogue is over.
//!
//! **State** is the section `net.services` ([`SECTION`]), registered only with the option.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::visit::{visit_enum, visit_wire};
use ngfxe_emu_state::{Visit, Visitor, Wire};
use ngfxe_gsm::ie::cstr;
use ngfxe_gsm::l3::ss as msg;
use ngfxe_gsm::lapdm::L3_MAX;
use ngfxe_gsm::lcs::Notice;
use ngfxe_gsm::sms::{self, ADDR_MAX};
use ngfxe_gsm::ss::{self, BasicService, Ber, Component, UssdData, code, error, op, tag};

use crate::bss::u32_enum;
use crate::mailbox::Mailbox;
use crate::ota::Carry;
use crate::position::{Fate, Positions, TAKES_NONE};
use crate::second::Beside;
use crate::{CStr, CallState, DED, Effects, Purpose, Vnet, vlog, vout};

/// The section's leaf. It reads version 1 as its own: a service message held for the phone was a text or a question there,
/// in the octet that now also tells the position requests ([`Start`]).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.services", STATE_VERSION).reading_from(1);
/// The section's version.
pub const STATE_VERSION: u32 = 2;

/// The operator's own service code.
pub const MENU: &str = "*100#";

/// **\[S\]** Seconds the network waits for the phone's answer in a dialogue (a person reads and types) before it ends
/// it; 29.002 gives the operation one to ten minutes.
const ANSWER_S: u64 = 180;
/// **\[S\]** Seconds between the menu's *Call me back* and the call: the phone is off the air by then.
const CALL_BACK_S: u64 = 8;
/// The number that call comes from.
const CALL_BACK_FROM: &[u8] = b"100";

/// The basic service groups (22.004) a service is kept for.
const GROUPS: usize = 5;
/// Each group as an answer names it, and its word for a line.
const GROUP: [(BasicService, &str); GROUPS] = [
    (BasicService::Tele(0x10), "voice"),
    (BasicService::Tele(0x20), "text messages"),
    (BasicService::Tele(0x60), "fax"),
    (BasicService::Bearer(0x10), "data"),
    (BasicService::Bearer(0x18), "data (synchronous)"),
];
/// Speech, as a bit of a group mask.
const VOICE: u8 = 1 << 0;
const TEXTS: u8 = 1 << 1;
const FAX: u8 = 1 << 2;
const DATA: u8 = 1 << 3 | 1 << 4;
/// The groups a divert and call waiting apply to: all but short messages (22.082, 22.083).
const CALLS: u8 = VOICE | FAX | DATA;

/// The groups the service `b` of a request names (29.002 MAP-TS-Code, MAP-BS-Code); all of them for a request that
/// names none.
fn groups_of(b: Option<BasicService>) -> u8 {
    match b {
        None => CALLS | TEXTS,
        Some(BasicService::Tele(t)) => match t {
            0x00 => VOICE | TEXTS | FAX,
            0x10..=0x1F => VOICE,
            0x20..=0x2F => TEXTS,
            0x60..=0x6F => FAX,
            0x70..=0x7F => TEXTS | FAX,
            0x80 => VOICE | FAX,
            _ => 0,
        },
        Some(BasicService::Bearer(b)) => match b {
            0x10..=0x17 | 0x60..=0x67 => 1 << 3,
            0x18..=0x1F | 0x68..=0x6F => 1 << 4,
            _ => DATA,
        },
    }
}

/// The kinds of divert, in the order [`Services::diverts`] keeps them.
const DIVERTS: [(u8, &str); 4] = [
    (code::CFU, "all calls"),
    (code::CFB, "if busy"),
    (code::CFNRY, "if not answered"),
    (code::CFNRC, "if out of reach"),
];
/// The kinds of barring, in the order [`Services::barred`] keeps them.
const BARRINGS: [(u8, &str); 5] = [
    (code::BAOC, "outgoing calls"),
    (code::BOIC, "international calls"),
    (code::BOIC_EX_HOME, "international calls except to the home country"),
    (code::BAIC, "incoming calls"),
    (code::BIC_ROAMING, "incoming calls when abroad"),
];

/// The kinds of divert SS code `c` names, as a mask over [`DIVERTS`]; 0 for another service.
const fn diverts_of(c: u8) -> u8 {
    match c {
        code::ALL_DIVERTS => 0b1111,
        code::ALL_CONDITIONAL_DIVERTS => 0b1110,
        code::CFU => 1 << 0,
        code::CFB => 1 << 1,
        code::CFNRY => 1 << 2,
        code::CFNRC => 1 << 3,
        _ => 0,
    }
}

/// The kinds of barring SS code `c` names, as a mask over [`BARRINGS`]; 0 for another service.
const fn barrings_of(c: u8) -> u8 {
    match c {
        code::ALL_BARRING => 0b11111,
        code::ALL_OUTGOING_BARRING => 0b00111,
        code::ALL_INCOMING_BARRING => 0b11000,
        code::BAOC => 1 << 0,
        code::BOIC => 1 << 1,
        code::BOIC_EX_HOME => 1 << 2,
        code::BAIC => 1 << 3,
        code::BIC_ROAMING => 1 << 4,
        _ => 0,
    }
}

/// The places of the bits set in `mask`.
fn each(mask: u8) -> impl Iterator<Item = usize> {
    (0..8).filter(move |k| mask & 1 << k != 0)
}

/// A service in a line's words.
fn name_of(c: u8) -> String {
    let kind = |of: &str, all: &[(u8, &str)]| match all.iter().find(|k| k.0 == c) {
        Some(k) => format!("{of}, {}", k.1),
        None => format!("{of}, every kind"),
    };
    match c {
        _ if diverts_of(c) != 0 => kind("call divert", &DIVERTS),
        _ if barrings_of(c) != 0 => kind("call barring", &BARRINGS),
        code::CW => String::from("call waiting"),
        code::CLIP => String::from("the caller's number shown"),
        code::CLIR => String::from("the phone's number hidden"),
        code::COLP => String::from("the number reached shown"),
        _ => format!("service 0x{c:02X}"),
    }
}

/// The groups of `mask` in a line's words.
fn names_of(mask: u8) -> String {
    let mut s = String::new();
    for g in each(mask) {
        if !s.is_empty() {
            s.push_str(", ");
        }
        s.push_str(GROUP[g].1);
    }
    s
}

/// Room for a divert's number as the phone sent it: the type octet and two digits an octet.
const NUMBER_OCTETS: usize = 1 + ADDR_MAX / 2;
/// **\[S\]** Seconds before a divert *if not answered* takes a call, where the phone names none (22.082: 5 to 30).
const NO_ANSWER_S: u8 = 20;

/// One divert for one group.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
struct Divert {
    /// It is on.
    on: bool,
    /// Octets of the number; 0: none is registered.
    len: u8,
    /// The number: the type and plan octet, then the digits.
    number: [u8; NUMBER_OCTETS],
    /// *If not answered*: seconds before the call goes on.
    after_s: u8,
}

impl Divert {
    /// Its SS-Status.
    const fn status(&self) -> u8 {
        ss::STATUS_PROVISIONED
            | if self.len != 0 { ss::STATUS_REGISTERED } else { 0 }
            | if self.on { ss::STATUS_ACTIVE } else { 0 }
    }
}

u32_enum! {
    /// What a dialogue waits for.
    Stage {
        /// Nothing: no dialogue, or one whose request is to come.
        None = 0,
        /// The barring password, to turn a barring on or off.
        Password = 1,
        /// The present password, before a new one.
        OldPassword = 2,
        /// The new password.
        NewPassword = 3,
        /// The new password once more.
        NewAgain = 4,
        /// The choice from the operator's menu.
        Choice = 5,
        /// The answer to a service message the network started.
        Told = 6,
        /// The answer to a position request ([`crate::position`]).
        Located = 7,
    }
}

u32_enum! {
    /// What the network starts a dialogue for.
    Start {
        /// A text.
        Text = 0,
        /// A question, answered with a text.
        Question = 1,
        /// Somebody asks where the phone is, and it tells its user ([`Notice::Tell`]).
        Position = 2,
        /// It asks its user; no answer allows it.
        PositionElseYes = 3,
        /// It asks its user; no answer refuses it.
        PositionElseNo = 4,
    }
}

impl Start {
    /// What the phone is to do with a position request; `None` for a service message.
    pub(crate) const fn notice(self) -> Option<Notice> {
        match self {
            Start::Text | Start::Question => None,
            Start::Position => Some(Notice::Tell),
            Start::PositionElseYes => Some(Notice::AskElseYes),
            Start::PositionElseNo => Some(Notice::AskElseNo),
        }
    }
}

/// One octet in a snapshot, where version 1 had the flag of a question.
impl Wire<u8> for Start {
    fn to_wire(&self) -> u8 {
        *self as u8
    }
    fn from_wire(w: u8) -> Option<Self> {
        Wire::<u32>::from_wire(w.into())
    }
}

/// The dialogue in progress.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Dialogue {
    /// The connection carrying it; −1 = none.
    ded: i32,
    /// The transaction identifier as the network sends it, flag included.
    ti: u8,
    /// What it waits for.
    stage: Stage,
    /// The number of the phone's request, for its result.
    id: u8,
    /// The phone's operation.
    op: u8,
    /// Its service.
    code: u8,
    /// The groups it is about.
    groups: u8,
    /// The number of the network's request the phone answers.
    asked: u8,
    /// The new password, between its two entries.
    password: [u8; 4],
    /// When the network ends it unanswered, in machine ticks.
    until: u64,
}

impl Dialogue {
    const NONE: Dialogue = Dialogue {
        ded: -1,
        ti: 0,
        stage: Stage::None,
        id: 0,
        op: 0,
        code: 0,
        groups: 0,
        asked: 0,
        password: [0; 4],
        until: 0,
    };
}

/// What the network holds for the phone, to start a dialogue with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Told {
    /// One is held.
    held: bool,
    /// What it is.
    start: Start,
    /// The text; of a position request, who asks.
    text: UssdData,
}

/// The subscriber's services and the dialogue about them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Services {
    /// Each kind of divert ([`DIVERTS`]) for each group.
    diverts: [[Divert; GROUPS]; DIVERTS.len()],
    /// The groups call waiting is on for.
    waiting: u8,
    /// The groups each kind of barring ([`BARRINGS`]) is on for.
    barred: [u8; BARRINGS.len()],
    /// The barring password.
    password: [u8; 4],
    /// The dialogue in progress.
    talk: Dialogue,
    /// The service message to come.
    told: Told,
    /// The next number of a request of the network's.
    next_id: u8,
    /// When the operator calls the phone, as asked from its menu, in machine ticks; 0 = never.
    call_back_at: u64,
    /// The second call.
    pub(crate) beside: Beside,
    /// The voice mailbox.
    pub(crate) mailbox: Mailbox,
    /// Whether the phone takes position requests, and the last one (section `net.position`).
    pub(crate) positions: Positions,
}

/// A divert that is on, for speech calls.
pub(crate) struct Diverted {
    /// The number, NUL-terminated.
    pub(crate) number: [u8; ADDR_MAX + 2],
    /// *If not answered*: the wait, in seconds.
    pub(crate) after_s: u8,
    /// Its kind in a line's words.
    pub(crate) what: &'static str,
}

impl Default for Services {
    /// As an operator gives them: nothing diverted or barred, call waiting on, the password `0000`.
    fn default() -> Self {
        Services {
            diverts: Default::default(),
            waiting: CALLS,
            barred: [0; BARRINGS.len()],
            password: *b"0000",
            talk: Dialogue::NONE,
            told: Told {
                held: false,
                start: Start::Text,
                text: UssdData {
                    dcs: 0,
                    len: 0,
                    octets: [0; ss::USSD_MAX],
                },
            },
            next_id: 0,
            call_back_at: 0,
            beside: Beside::default(),
            mailbox: Mailbox::default(),
            positions: Positions::default(),
        }
    }
}

/// What the network answers a request with.
enum Answer {
    /// The end: the component of RELEASE COMPLETE.
    End(Box<Ber>),
    /// A question of the network's first.
    Ask(Stage),
}

impl Services {
    /// The divert of SS code `kind` for speech, if it is on.
    pub(crate) fn diverted(&self, kind: u8) -> Option<Diverted> {
        let k = DIVERTS.iter().position(|d| d.0 == kind)?;
        let d = self.diverts[k][0];
        let mut number = [0u8; ADDR_MAX + 2];
        (d.on && ss::address(&d.number[..usize::from(d.len)], &mut number)).then_some(Diverted {
            number,
            after_s: d.after_s,
            what: DIVERTS[k].1,
        })
    }

    /// Whether the barring of SS code `kind` is on for speech.
    pub(crate) fn bars(&self, kind: u8) -> bool {
        BARRINGS
            .iter()
            .zip(self.barred)
            .any(|(b, on)| b.0 == kind && on & VOICE != 0)
    }

    /// Whether call waiting is on for speech.
    pub(crate) const fn call_waiting(&self) -> bool {
        self.waiting & VOICE != 0
    }

    /// `parameter`'s result for the phone's request.
    fn result(&self, b: Ber) -> Answer {
        Answer::End(Box::new(b.result(self.talk.id, self.talk.op)))
    }

    /// The error `e` for it.
    fn error(&self, e: u8) -> Answer {
        Answer::End(Box::new(Ber::error(self.talk.id, e)))
    }

    /// An empty result with the status `s` alone (29.002 InterrogateSS-Res `ss-Status`).
    fn status(&self, s: u8) -> Answer {
        let mut b = Ber::default();
        b.tlv(0x80, &[s]);
        self.result(b)
    }

    /// The state of the diverts `kinds` for the dialogue's groups, as 29.002's ForwardingInfo names one service.
    fn divert_info(&self, kind: usize, c: u8) -> Ber {
        let mut b = Ber::default();
        self.divert_list(&mut b, kind, self.talk.groups);
        b.wrap(tag::SEQUENCE, 0);
        b.tlv(tag::OCTETS, &[c]);
        b.wrap(0xA0, 0);
        b
    }

    /// Divert `kind` for each of `groups`, a ForwardingFeature each.
    fn divert_list(&self, b: &mut Ber, kind: usize, groups: u8) {
        for g in (0..GROUPS).rev().filter(|g| groups & 1 << g != 0) {
            let (since, d) = (b.len(), &self.diverts[kind][g]);
            if d.len != 0 {
                if DIVERTS[kind].0 == code::CFNRY {
                    b.tlv(0x87, &[d.after_s]);
                }
                b.tlv(0x85, &d.number[..usize::from(d.len)]);
            }
            b.tlv(0x84, &[d.status()]);
            GROUP[g].0.write(b);
            b.wrap(tag::SEQUENCE, since);
        }
    }

    /// The groups of `on` as InterrogateSS answers for a service that is on or off: the list of the groups it is on
    /// for, or the status alone.
    fn on_for(&self, on: u8) -> Answer {
        if on == 0 {
            return self.status(ss::STATUS_PROVISIONED);
        }
        let mut b = Ber::default();
        for g in (0..GROUPS).rev().filter(|g| on & 1 << g != 0) {
            GROUP[g].0.write(&mut b);
        }
        b.wrap(0xA2, 0);
        self.result(b)
    }

    /// The groups a request `arg` of the applicable `all` is about.
    fn about(&mut self, arg: &[u8], all: u8) -> bool {
        self.talk.groups = groups_of(BasicService::among(arg)) & all;
        self.talk.groups != 0
    }

    /// Answers the operation on the service named in `arg`, the elements of its parameter.
    fn asked(&mut self, arg: &[u8]) -> Answer {
        let Some(c) = ss::octet(arg, tag::OCTETS) else {
            return self.error(error::DATA_MISSING);
        };
        self.talk.code = c;
        if diverts_of(c) != 0 {
            return self.divert_asked(arg);
        }
        if barrings_of(c) != 0 {
            return self.barring_asked(arg);
        }
        match (c, self.talk.op) {
            (code::CW, op::ACTIVATE_SS | op::DEACTIVATE_SS | op::INTERROGATE_SS) => {
                if !self.about(arg, CALLS) {
                    return self.error(error::ILLEGAL_SS_OPERATION);
                }
                let groups = self.talk.groups;
                match self.talk.op {
                    op::ACTIVATE_SS => self.waiting |= groups,
                    op::DEACTIVATE_SS => self.waiting &= !groups,
                    _ => return self.on_for(self.waiting & groups),
                }
                let on = self.waiting & groups != 0;
                let mut b = Ber::default();
                for g in (0..GROUPS).rev().filter(|g| groups & 1 << g != 0) {
                    GROUP[g].0.write(&mut b);
                }
                b.wrap(tag::SEQUENCE, 0);
                b.tlv(0x84, &[ss::STATUS_PROVISIONED | u8::from(on)]);
                b.tlv(tag::OCTETS, &[c]);
                b.wrap(0xA3, 0);
                self.result(b)
            }
            // shown to the phone, and the phone's own hidden only when a call asks (temporary, sent by default)
            (code::CLIP, op::INTERROGATE_SS) => self.status(ss::STATUS_PROVISIONED | ss::STATUS_ACTIVE),
            (code::CLIR, op::INTERROGATE_SS) => {
                let mut b = Ber::default();
                b.tlv(tag::ENUMERATED, &[2]);
                b.tlv(tag::OCTETS, &[ss::STATUS_PROVISIONED | ss::STATUS_ACTIVE]);
                b.wrap(0xA4, 0);
                self.result(b)
            }
            (code::COLP, op::INTERROGATE_SS) => self.status(0),
            (code::CW | code::CLIP | code::CLIR | code::COLP, _) => self.error(error::ILLEGAL_SS_OPERATION),
            _ => self.error(error::FACILITY_NOT_SUPPORTED),
        }
    }

    /// A request about a divert.
    fn divert_asked(&mut self, arg: &[u8]) -> Answer {
        let (c, kinds) = (self.talk.code, diverts_of(self.talk.code));
        if !self.about(arg, CALLS) {
            return self.error(error::ILLEGAL_SS_OPERATION);
        }
        let groups = self.talk.groups;
        let all = || each(kinds).flat_map(move |k| each(groups).map(move |g| (k, g)));
        match self.talk.op {
            op::INTERROGATE_SS => {
                if !kinds.is_power_of_two() {
                    return self.error(error::ILLEGAL_SS_OPERATION); // 24.082 s1.6: one at a time
                }
                let kind = kinds.trailing_zeros() as usize;
                let on = each(groups).filter(|&g| self.diverts[kind][g].len != 0);
                let kept = on.fold(0, |m, g| m | 1 << g);
                if kept == 0 {
                    return self.status(ss::STATUS_PROVISIONED);
                }
                let mut b = Ber::default();
                self.divert_list(&mut b, kind, kept);
                b.wrap(0xA3, 0);
                return self.result(b);
            }
            op::REGISTER_SS => {
                let Some(n) = ss::find(arg, 0x84) else {
                    return self.error(error::DATA_MISSING);
                };
                let mut num = [0u8; ADDR_MAX + 2];
                if n.len() > NUMBER_OCTETS || !ss::address(n, &mut num) {
                    return self.error(error::UNEXPECTED_DATA_VALUE);
                }
                let after_s = ss::octet(arg, 0x85).unwrap_or(NO_ANSWER_S).clamp(5, 30);
                for (k, g) in all() {
                    let d = &mut self.diverts[k][g];
                    *d = Divert {
                        on: true,
                        len: n.len() as u8,
                        number: [0; NUMBER_OCTETS],
                        after_s,
                    };
                    d.number[..n.len()].copy_from_slice(n);
                }
            }
            op::ERASE_SS => {
                for (k, g) in all() {
                    self.diverts[k][g] = Divert::default();
                }
            }
            op::ACTIVATE_SS => {
                if !all().any(|(k, g)| self.diverts[k][g].len != 0) {
                    return self.error(error::SS_ERROR_STATUS); // no number to divert to
                }
                for (k, g) in all() {
                    let d = &mut self.diverts[k][g];
                    d.on = d.len != 0;
                }
            }
            _ => {
                for (k, g) in all() {
                    self.diverts[k][g].on = false;
                }
            }
        }
        // 24.082 s1.2.1: for every divert at once, the state of the first
        let first = kinds.trailing_zeros() as usize;
        self.result(self.divert_info(first, if c == code::ALL_DIVERTS { code::CFU } else { c }))
    }

    /// A request about a barring: turned on and off only with the password.
    fn barring_asked(&mut self, arg: &[u8]) -> Answer {
        let kinds = barrings_of(self.talk.code);
        if !self.about(arg, CALLS | TEXTS) {
            return self.error(error::ILLEGAL_SS_OPERATION);
        }
        match self.talk.op {
            op::ACTIVATE_SS | op::DEACTIVATE_SS => Answer::Ask(Stage::Password),
            op::INTERROGATE_SS if kinds.is_power_of_two() => {
                self.on_for(self.barred[kinds.trailing_zeros() as usize] & self.talk.groups)
            }
            _ => self.error(error::ILLEGAL_SS_OPERATION),
        }
    }

    /// The password `given` in the present stage.
    fn password_given(&mut self, given: &[u8]) -> Answer {
        let right = given == self.password;
        match self.talk.stage {
            Stage::Password if right => {
                let (groups, on) = (self.talk.groups, self.talk.op == op::ACTIVATE_SS);
                for k in each(barrings_of(self.talk.code)) {
                    if on {
                        self.barred[k] |= groups;
                    } else {
                        self.barred[k] &= !groups;
                    }
                }
                let mut b = Ber::default();
                for g in (0..GROUPS).rev().filter(|g| groups & 1 << g != 0) {
                    let since = b.len();
                    b.tlv(0x84, &[ss::STATUS_PROVISIONED | u8::from(on)]);
                    GROUP[g].0.write(&mut b);
                    b.wrap(tag::SEQUENCE, since);
                }
                b.wrap(tag::SEQUENCE, 0);
                b.tlv(tag::OCTETS, &[self.talk.code]);
                b.wrap(0xA1, 0);
                self.result(b)
            }
            Stage::OldPassword if right => Answer::Ask(Stage::NewPassword),
            Stage::Password | Stage::OldPassword => self.error(error::NEGATIVE_PW_CHECK),
            Stage::NewPassword => match <[u8; 4]>::try_from(given) {
                Ok(p) if p.iter().all(u8::is_ascii_digit) => {
                    self.talk.password = p;
                    Answer::Ask(Stage::NewAgain)
                }
                _ => self.error(error::PW_REGISTRATION_FAILURE),
            },
            _ if given == self.talk.password => {
                self.password = self.talk.password;
                let mut b = Ber::default();
                b.tlv(tag::DIGITS, &self.password);
                self.result(b)
            }
            _ => self.error(error::PW_REGISTRATION_FAILURE),
        }
    }

    /// Whether a dialogue runs on the connection `di`.
    fn talks_on(&self, di: usize) -> bool {
        self.talk.ded == di as i32
    }
}

impl Vnet {
    /// `VNET ss: <what>`.
    fn ss_say(&self, fx: &mut Effects, what: &str) {
        vlog!(self, fx, "VNET ss: {what}");
    }

    /// Sends the phone a service message (24.090 s5): `text`, which `ask` makes a question. It goes on the call in
    /// progress, or the phone is paged for it. False, with a line, without the services, for a phone not registered,
    /// or while another waits.
    pub fn ussd_to_ms(&mut self, fx: &mut Effects, text: &str, ask: bool) -> bool {
        let start = if ask { Start::Question } else { Start::Text };
        self.start_to_ms(
            fx,
            start,
            UssdData::of(text),
            &format!("service message for the phone: \"{text}\""),
        )
    }

    /// Holds `text` for the phone, for the dialogue `start`, and calls it to the network; `line` is the host's.
    pub(crate) fn start_to_ms(&mut self, fx: &mut Effects, start: Start, text: UssdData, line: &str) -> bool {
        let why = match self.services.as_deref() {
            None => Some("this network has no services (--net services=on)"),
            Some(_) if !self.sub.registered => Some("the phone is not registered"),
            Some(s) if s.told.held => Some("another waits for the phone"),
            Some(_) if start.notice().is_some() && self.takes_positions() == Some(false) => Some(TAKES_NONE),
            Some(_) => None,
        };
        if let Some(why) = why {
            vout!(self, fx, "NET  {line}: not sent, {why}");
            return false;
        }
        if let Some(s) = self.services.as_deref_mut() {
            s.told = Told {
                held: true,
                start,
                text,
            };
            if start.notice().is_some() {
                s.positions.fate = Fate::Waits;
            }
        }
        vout!(self, fx, "NET  {line}");
        let on_call = usize::try_from(self.call.ded)
            .ok()
            .filter(|_| self.call.state == CallState::Active);
        if let Some(di) = on_call {
            self.services_go_on(fx, di);
        } else if self.page_left == 0 {
            self.page(fx);
        }
        true
    }

    /// A service message waits for the phone, and no dialogue is in its way.
    pub(crate) fn services_due(&self) -> bool {
        self.services.as_deref().is_some_and(|s| s.told.held && s.talk.ded < 0)
    }

    /// The page for a service message went unanswered: it is dropped (it is of the moment, never stored).
    pub(crate) fn services_unreachable(&mut self, fx: &mut Effects) {
        if let Some(s) = self.services.as_deref_mut()
            && core::mem::take(&mut s.told.held)
        {
            let what = match s.told.start.notice() {
                Some(_) => {
                    s.positions.fate = Fate::Unreached;
                    "position request"
                }
                None => "service message",
            };
            vout!(self, fx, "NET  {what} dropped: the phone did not answer");
        }
    }

    /// What the connection `di` was made for is over: whether it stays up for a dialogue running on it, or for the
    /// service message waiting, which begins here.
    pub(crate) fn services_go_on(&mut self, fx: &mut Effects, di: usize) -> bool {
        let Some(s) = self.services.as_deref_mut() else {
            return false;
        };
        if s.talks_on(di) {
            return true;
        }
        if !s.told.held || s.talk.ded >= 0 {
            return false;
        }
        s.told.held = false;
        let (start, text) = (s.told.start, s.told.text);
        if start.notice().is_some() && s.positions.taken() == Some(false) {
            s.positions.fate = Fate::NotTaken;
            vout!(self, fx, "NET  position request: not sent, {TAKES_NONE}");
            return false;
        }
        s.talk = Dialogue {
            ded: di as i32,
            stage: Stage::Told,
            ..Dialogue::NONE
        };
        let (what, b) = if let Some(notice) = start.notice() {
            s.talk.stage = Stage::Located;
            s.talk.code = notice as u8;
            (op::LOCATION_NOTIFICATION, crate::position::request(notice, &text))
        } else {
            let mut b = Ber::default();
            text.write(&mut b);
            let ask = start == Start::Question;
            (if ask { op::USSD_REQUEST } else { op::USSD_NOTIFY }, b)
        };
        self.services_ask(fx, msg::REGISTER, b, None, what);
        true
    }

    /// The dialogue on `from` is now on `to` (the connection moved to the TCH/F).
    pub(crate) fn services_moved(&mut self, from: usize, to: usize) {
        if let Some(s) = self.services.as_deref_mut()
            && s.talks_on(from)
        {
            s.talk.ded = to as i32;
        }
    }

    /// The connection `di` is gone, and a dialogue on it with it.
    pub(crate) fn services_lost(&mut self, di: usize) {
        if let Some(s) = self.services.as_deref_mut()
            && s.talks_on(di)
        {
            if s.talk.stage == Stage::Located {
                s.positions.fate = Fate::Unreached;
            }
            s.talk = Dialogue::NONE;
        }
    }

    /// The services' timed actions: a dialogue the phone leaves unanswered ends, and the operator's call back.
    pub(crate) fn services_tick(&mut self, fx: &mut Effects) {
        self.mailbox_tick(fx);
        let now = self.now;
        let Some(s) = self.services.as_deref_mut() else { return };
        let late = s.talk.ded >= 0 && s.talk.stage != Stage::None && now >= s.talk.until;
        let call = s.call_back_at != 0 && now >= s.call_back_at;
        if call {
            s.call_back_at = 0;
        }
        if late {
            match self.services_notice() {
                Some(notice) => self.position_unanswered(fx, notice),
                None => vout!(self, fx, "NET  service request: no answer from the phone, ended"),
            }
            self.services_end(fx, None);
        }
        if call {
            self.call_to_ms(fx, CALL_BACK_FROM);
        }
    }

    /// What the phone was told to do with the position request in progress, if that is what the dialogue is about.
    fn services_notice(&self) -> Option<Notice> {
        let t = &self.services.as_deref()?.talk;
        (t.stage == Stage::Located).then(|| Notice::of(t.code))
    }

    /// Sends `facility` in a message of type `ty` on the dialogue's transaction.
    fn services_send(&mut self, ty: u8, facility: &[u8]) {
        let Some((di, ti)) = self.services.as_deref().map(|s| (s.talk.ded, s.talk.ti)) else {
            return;
        };
        let mut m = [0u8; L3_MAX];
        let n = ss::message(ti, ty, facility, &mut m);
        if let Some(d) = usize::try_from(di).ok().and_then(|di| self.ded.get_mut(di)) {
            let _ = d.l2[0].send(&m[..n]);
        }
    }

    /// The network's own request `what` with the parameter `b`, in a message of type `ty`; then the phone's answer is
    /// waited for.
    fn services_ask(&mut self, fx: &mut Effects, ty: u8, b: Ber, linked: Option<u8>, what: u8) {
        let wait = match what {
            op::LOCATION_NOTIFICATION => crate::position::ANSWER_S,
            _ => ANSWER_S,
        };
        let until = self.now.wrapping_add(self.ms_ticks(wait * 1000));
        let Some(s) = self.services.as_deref_mut() else { return };
        s.next_id = s.next_id.wrapping_add(1) & 0x7F;
        s.talk.asked = s.next_id;
        s.talk.until = until;
        let b = b.invoke(s.next_id, linked, what);
        self.services_send(ty, b.done().unwrap_or_default());
        self.ss_say(fx, if ty == msg::REGISTER { "REGISTER" } else { "FACILITY" });
    }

    /// Ends the dialogue with `last` in RELEASE COMPLETE, and the connection unless something else runs on it.
    fn services_end(&mut self, fx: &mut Effects, last: Option<&Ber>) {
        let Some(s) = self.services.as_deref() else { return };
        let di = s.talk.ded;
        match last.and_then(Ber::done) {
            Some(f) => self.services_send(msg::RELEASE_COMPLETE, f),
            None => {
                let ti = s.talk.ti;
                if let Some(d) = usize::try_from(di).ok().and_then(|di| self.ded.get_mut(di)) {
                    let _ = d.l2[0].send(&[(ti << 4) | ngfxe_gsm::l3::PD_SS, msg::RELEASE_COMPLETE]);
                }
            }
        }
        self.ss_say(fx, "RELEASE COMPLETE");
        self.services_over(fx);
    }

    /// The dialogue is over: its connection too, where it was made for one or outlived what it was made for, unless a
    /// call runs on it.
    fn services_over(&mut self, fx: &mut Effects) {
        let Some(s) = self.services.as_deref_mut() else { return };
        let di = core::mem::replace(&mut s.talk, Dialogue::NONE).ded;
        let Ok(di) = usize::try_from(di) else { return };
        if matches!(self.ded[di].purpose, Purpose::MoService | Purpose::MtService) && !self.carries_call(di) {
            self.rr_done(fx, di);
        }
    }

    /// Acts on an answer: the end, or the network's own question.
    fn services_answer(&mut self, fx: &mut Effects, a: Answer) {
        let stage = match a {
            Answer::End(b) => return self.services_end(fx, Some(&b)),
            Answer::Ask(stage) => stage,
        };
        let Some(s) = self.services.as_deref_mut() else { return };
        s.talk.stage = stage;
        let id = s.talk.id;
        let mut b = Ber::default();
        // 29.002 GuidanceInfo: the password, the new one, the new one again
        b.tlv(
            tag::ENUMERATED,
            &[match stage {
                Stage::NewPassword => 1,
                Stage::NewAgain => 2,
                _ => 0,
            }],
        );
        self.services_ask(fx, msg::FACILITY, b, Some(id), op::GET_PASSWORD);
    }

    /// A message of protocol discriminator 11 from the phone on `di`.
    pub(crate) fn services_l3(&mut self, fx: &mut Effects, di: usize, m: &[u8]) {
        let (ti, ty) = (m[0] >> 4, m[1] & 0x3F);
        let Some(s) = self.services.as_deref_mut() else { return };
        if ty == msg::REGISTER {
            if s.talk.ded >= 0 {
                // 24.090 s6.1: one at a time
                let _ = self.ded[di].l2[0].send(&[((ti ^ 8) << 4) | ngfxe_gsm::l3::PD_SS, msg::RELEASE_COMPLETE]);
                return self.ss_say(fx, "REGISTER during a dialogue -> RELEASE COMPLETE");
            }
            s.talk = Dialogue {
                ded: di as i32,
                ti: ti ^ 8,
                ..Dialogue::NONE
            };
            self.ss_say(fx, "REGISTER");
            return self.services_request(fx, ss::facility_of(m).and_then(ss::component));
        }
        if !s.talks_on(di) || s.talk.ti != ti ^ 8 {
            return vlog!(self, fx, "VNET ss: message 0x{ty:02X} of no dialogue, ignored");
        }
        match ty {
            msg::FACILITY => {
                self.ss_say(fx, "FACILITY");
                self.services_reply(fx, ss::facility_of(m).and_then(ss::component));
            }
            msg::RELEASE_COMPLETE => {
                self.ss_say(fx, "RELEASE COMPLETE from the phone");
                match self.services_notice() {
                    Some(notice) => {
                        self.position_answered(fx, notice, ss::facility_of(m).and_then(ss::component));
                    }
                    None => vout!(self, fx, "NET  service request ended by the phone"),
                }
                self.services_over(fx);
            }
            _ => vlog!(self, fx, "VNET ss: message 0x{ty:02X}, ignored"),
        }
    }

    /// The request that begins a dialogue.
    fn services_request(&mut self, fx: &mut Effects, c: Option<Component<'_>>) {
        let Some(Component::Invoke { id, op: what, arg }) = c else {
            vout!(self, fx, "NET  service request from the phone not understood");
            return self.services_end(fx, None);
        };
        let Some(s) = self.services.as_deref_mut() else { return };
        s.talk.id = id;
        s.talk.op = what;
        let parameter = ss::find(arg, tag::SEQUENCE).unwrap_or_default();
        let answer = match what {
            op::PROCESS_USSD => return self.code_from_ms(fx, arg),
            op::REGISTER_SS | op::ERASE_SS | op::ACTIVATE_SS | op::DEACTIVATE_SS | op::INTERROGATE_SS => {
                s.asked(parameter)
            }
            op::REGISTER_PASSWORD => {
                s.talk.code = ss::octet(arg, tag::OCTETS).unwrap_or(code::ALL_BARRING);
                Answer::Ask(Stage::OldPassword)
            }
            _ => Answer::End(Box::new(Ber::reject(id, ss::PROBLEM_UNRECOGNIZED_OPERATION))),
        };
        self.services_line(fx, &answer);
        self.services_answer(fx, answer);
    }

    /// The host's line for a request the network answered.
    fn services_line(&self, fx: &mut Effects, a: &Answer) {
        let (true, Some(s)) = (self.out, self.services.as_deref()) else {
            return;
        };
        let (t, name) = (&s.talk, name_of(s.talk.code));
        let what = match t.op {
            op::REGISTER_SS => "set",
            op::ERASE_SS => "cancelled",
            op::ACTIVATE_SS => "turned on",
            op::DEACTIVATE_SS => "turned off",
            op::REGISTER_PASSWORD => "a new password",
            op::INTERROGATE_SS => "asked for",
            _ => "not known",
        };
        let to = match (t.op, diverts_of(t.code)) {
            (op::REGISTER_SS, kinds @ 1..) => {
                let d = &s.diverts[kinds.trailing_zeros() as usize][t.groups.trailing_zeros().min(4) as usize];
                let mut num = [0u8; ADDR_MAX + 2];
                ss::address(&d.number[..usize::from(d.len)], &mut num);
                format!(" to {}", CStr(&num))
            }
            _ => String::new(),
        };
        let refused = matches!(a, Answer::End(b)
            if matches!(b.done().and_then(ss::component), Some(Component::Error { .. } | Component::Reject)));
        vout!(
            self,
            fx,
            "NET  service request from the phone: {name} {what}{to}{}{}",
            match names_of(t.groups) {
                n if n.is_empty() => n,
                n => format!(" ({n})"),
            },
            match a {
                Answer::Ask(_) => ": the password first",
                Answer::End(_) if refused => ": refused",
                Answer::End(_) => "",
            }
        );
    }

    /// The phone's answer to the network's question.
    fn services_reply(&mut self, fx: &mut Effects, c: Option<Component<'_>>) {
        if let Some(notice) = self.services_notice() {
            self.position_answered(fx, notice, c);
            return self.services_end(fx, None);
        }
        let Some(s) = self.services.as_deref_mut() else { return };
        let (stage, asked) = (s.talk.stage, s.talk.asked);
        let arg = match c {
            Some(Component::Result { id, arg }) if id == asked => arg,
            Some(Component::Error { code, .. }) => {
                vout!(self, fx, "NET  the phone refuses the service message (error {code})");
                return self.services_end(fx, None);
            }
            _ => return self.services_end(fx, None),
        };
        match stage {
            Stage::Choice => self.choice_from_ms(fx, arg),
            Stage::Told => {
                let mut text = [0u8; ss::USSD_UTF8];
                if ss::ussd_text(arg, &mut text).is_some() {
                    vout!(
                        self,
                        fx,
                        "NET  the phone answers the service message: \"{}\"",
                        CStr(&text)
                    );
                } else {
                    vout!(self, fx, "NET  service message shown by the phone");
                }
                self.services_end(fx, None);
            }
            Stage::None | Stage::Located => self.services_end(fx, None),
            _ => {
                let answer = s.password_given(ss::find(arg, tag::DIGITS).unwrap_or_default());
                if matches!(answer, Answer::End(_)) {
                    self.services_line(fx, &answer);
                }
                self.services_answer(fx, answer);
            }
        }
    }

    // --- the operator's service codes ----------------------------------------------------------------------------------

    /// Ends the dialogue with `text` as the result of the phone's code.
    fn code_answer(&mut self, fx: &mut Effects, text: &str) {
        let Some(s) = self.services.as_deref() else { return };
        let mut b = Ber::default();
        UssdData::of(text).write(&mut b);
        let b = b.result(s.talk.id, s.talk.op);
        self.services_end(fx, Some(&b));
    }

    /// A service code from the phone: the operator's menu, or a text that says it is not one.
    fn code_from_ms(&mut self, fx: &mut Effects, arg: &[u8]) {
        let mut text = [0u8; ss::USSD_UTF8];
        if ss::ussd_text(arg, &mut text).is_none() {
            vout!(self, fx, "NET  service code from the phone in an unknown alphabet");
            let id = self.services.as_deref().map_or(0, |s| s.talk.id);
            return self.services_end(fx, Some(&Ber::error(id, error::UNKNOWN_ALPHABET)));
        }
        vout!(self, fx, "NET  service code from the phone: {}", CStr(&text));
        if cstr(&text) != MENU.as_bytes() {
            return self.code_answer(fx, "This service code is not in use.");
        }
        let settings = if self.ota.is_some() {
            "\n3 Internet settings"
        } else {
            ""
        };
        let menu = format!(
            "{}\n1 Date and time\n2 Call me back{settings}",
            CStr(&self.cell.name_long)
        );
        let Some(s) = self.services.as_deref_mut() else { return };
        s.talk.stage = Stage::Choice;
        let mut b = Ber::default();
        UssdData::of(&menu).write(&mut b);
        self.services_ask(fx, msg::FACILITY, b, None, op::USSD_REQUEST);
    }

    /// The choice from the operator's menu.
    fn choice_from_ms(&mut self, fx: &mut Effects, arg: &[u8]) {
        let mut text = [0u8; ss::USSD_UTF8];
        let _ = ss::ussd_text(arg, &mut text);
        vout!(self, fx, "NET  the phone chooses {}", CStr(&text));
        match cstr(&text) {
            b"1" => {
                let t = sms::scts_in(self.seconds(), self.cell.zone_q);
                // the time stamp's semi-octets, tens in the low one
                let two = |o: u8| format!("{}{}", o & 0x0F, o >> 4);
                let now = format!(
                    "{}.{}.20{} {}:{}",
                    two(t[2]),
                    two(t[1]),
                    two(t[0]),
                    two(t[3]),
                    two(t[4])
                );
                self.code_answer(fx, &now);
            }
            b"2" => {
                let at = self.now.wrapping_add(self.ms_ticks(CALL_BACK_S * 1000));
                if let Some(s) = self.services.as_deref_mut() {
                    s.call_back_at = at;
                }
                self.code_answer(fx, "We are calling you.");
            }
            b"3" if self.ota.is_some() => {
                let sent = self.carry_to_ms(fx, Carry::All);
                self.code_answer(
                    fx,
                    if sent {
                        "The settings are on their way."
                    } else {
                        "There are no settings for this phone."
                    },
                );
            }
            _ => self.code_answer(fx, "That is not one of the choices."),
        }
    }
}

impl Visit for Services {
    fn visit(&mut self, v: &mut dyn Visitor) {
        for kind in &mut self.diverts {
            for d in kind {
                v.field("diverts[i][j].on");
                v.bool(&mut d.on);
                v.field("diverts[i][j].len");
                v.u8(&mut d.len);
                if v.ok() && usize::from(d.len) > NUMBER_OCTETS {
                    v.fail(ResultCode::ErrFormat, format!("a divert to {} octets", d.len));
                    return;
                }
                v.field("diverts[i][j].number");
                v.bytes(&mut d.number);
                v.field("diverts[i][j].after_s");
                v.u8(&mut d.after_s);
            }
        }
        v.field("waiting");
        v.u8(&mut self.waiting);
        v.field("barred");
        v.bytes(&mut self.barred);
        v.field("password");
        v.bytes(&mut self.password);
        let t = &mut self.talk;
        v.field("talk.ded");
        v.int(&mut t.ded);
        if v.ok() && !(-1..DED as i32).contains(&t.ded) {
            v.fail(
                ResultCode::ErrFormat,
                format!("a service dialogue on channel {}", t.ded),
            );
            return;
        }
        v.field("talk.ti");
        v.u8(&mut t.ti);
        v.field("talk.stage");
        visit_enum(v, &mut t.stage, 4, "talk.stage");
        v.field("talk.id");
        v.u8(&mut t.id);
        v.field("talk.op");
        v.u8(&mut t.op);
        v.field("talk.code");
        v.u8(&mut t.code);
        v.field("talk.groups");
        v.u8(&mut t.groups);
        v.field("talk.asked");
        v.u8(&mut t.asked);
        v.field("talk.password");
        v.bytes(&mut t.password);
        v.field("talk.until");
        v.u64(&mut t.until);
        let t = &mut self.told;
        v.field("told.held");
        v.bool(&mut t.held);
        v.field("told.start");
        visit_wire::<u8, _>(v, &mut t.start, "told.start");
        v.field("told.text.dcs");
        v.u8(&mut t.text.dcs);
        v.field("told.text.len");
        v.u8(&mut t.text.len);
        if v.ok() && usize::from(t.text.len) > ss::USSD_MAX {
            v.fail(
                ResultCode::ErrFormat,
                format!("a service message of {} octets", t.text.len),
            );
            return;
        }
        v.field("told.text.octets");
        v.bytes(&mut t.text.octets);
        v.field("next_id");
        v.u8(&mut self.next_id);
        v.field("call_back_at");
        v.u64(&mut self.call_back_at);
        self.beside.visit(v);
        self.mailbox.visit(v);
    }
}
