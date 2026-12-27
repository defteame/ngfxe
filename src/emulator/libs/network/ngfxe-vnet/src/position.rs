// SPDX-License-Identifier: MPL-2.0

//! Position requests (3GPP TS 24.030 s4.1; [`ngfxe_gsm::lcs`]): somebody asks the network where the phone is, the
//! phone tells its user or asks, and the network hears the answer. That is all: no place is measured, and none is
//! given to whoever asks.
//!
//! The request is a dialogue of the subscriber's services ([`crate::services`]), so it needs `--net services=on`, runs
//! beside a call or on a connection of its own, and is kept in a snapshot with them.
//!
//! **Which phones take one** each says itself, in the classmark it gives on every connection it asks for or answers a
//! page with (`Vnet::takes_positions`). The network keeps the last one, with what became of the last request (the
//! section `net.position`, [`SECTION`]), and sends no request to a phone whose software takes none.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_core::surface::PositionRequest;
use ngfxe_emu_core::visit::visit_enum;
use ngfxe_emu_state::{Visit, Visitor};
use ngfxe_gsm::ie::cstr;
use ngfxe_gsm::lcs::{self, NAME_MAX, Notice};
use ngfxe_gsm::ss::{Ber, Component, USSD_UTF8, UssdData, packed_text};

use crate::bss::u32_enum;
use crate::services::Start;
use crate::{Effects, Vnet, vout};

/// The section's leaf, registered with the services'.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.position", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// Why a phone is sent no request.
pub(crate) const TAKES_NONE: &str = "the phone's software takes none";

/// The octets of a classmark 2 (24.008 s10.5.1.6).
const CLASSMARK: usize = 3;

u32_enum! {
    /// What became of the last request.
    Fate {
        /// There was none.
        None = 0,
        /// It waits for the phone, or for its user.
        Waits = 1,
        /// The user allowed it.
        Allowed = 2,
        /// The user refused it.
        Refused = 3,
        /// The phone told its user.
        Shown = 4,
        /// Nobody answered, which allows it.
        NobodyAllowed = 5,
        /// Nobody answered, which refuses it.
        NobodyRefused = 6,
        /// The phone was not reached, or went away.
        Unreached = 7,
        /// The phone's software takes none.
        NotTaken = 8,
    }
}

impl From<Fate> for PositionRequest {
    fn from(f: Fate) -> PositionRequest {
        match f {
            Fate::None => PositionRequest::None,
            Fate::Waits => PositionRequest::Waits,
            Fate::Allowed => PositionRequest::Allowed,
            Fate::Refused => PositionRequest::Refused,
            Fate::Shown => PositionRequest::Shown,
            Fate::NobodyAllowed => PositionRequest::NobodyAllowed,
            Fate::NobodyRefused => PositionRequest::NobodyRefused,
            Fate::Unreached => PositionRequest::Unreached,
            Fate::NotTaken => PositionRequest::NotTaken,
        }
    }
}

/// The section `net.position`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Positions {
    /// The classmark 2 the phone last gave; all zero before the first, which no phone's is.
    classmark: [u8; CLASSMARK],
    /// What became of the last request.
    pub(crate) fate: Fate,
}

impl Positions {
    /// Keeps the classmark 2 `v`; one cut short is none.
    pub(crate) fn heard(&mut self, v: &[u8]) {
        if let Some(c) = v.first_chunk() {
            self.classmark = *c;
        }
    }

    /// Whether the phone takes a position request; `None` before it gave a classmark.
    pub(crate) fn taken(&self) -> Option<bool> {
        (self.classmark != [0; CLASSMARK]).then(|| lcs::takes_notifications(&self.classmark))
    }
}

impl Visit for Positions {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("classmark");
        v.bytes(&mut self.classmark);
        visit_enum(v, &mut self.fate, 1, "fate");
    }
}

/// How long the network waits for the answer, in seconds: the most 24.080 gives it (T(LCSN), 10 to 20 s).
pub(crate) const ANSWER_S: u64 = 20;

/// What becomes of a request with `notice` that nobody answers.
fn nobody(notice: Notice) -> Fate {
    match notice {
        Notice::Tell => Fate::Unreached,
        Notice::AskElseYes => Fate::NobodyAllowed,
        Notice::AskElseNo => Fate::NobodyRefused,
    }
}

/// Whether `who` is a number, with or without its plus; else it is a name.
fn is_number(who: &[u8]) -> bool {
    let digits = who.strip_prefix(b"+").unwrap_or(who);
    !digits.is_empty() && digits.iter().all(u8::is_ascii_digit)
}

/// The request's parameter for the asker held as `who`.
pub(crate) fn request(notice: Notice, who: &UssdData) -> Ber {
    let mut text = [0u8; USSD_UTF8];
    packed_text(&who.octets[..usize::from(who.len)], 0, &mut text);
    let who = cstr(&text);
    // a number is given as the name too: a phone names who asks by the name alone, and calls one without it unknown
    // [C:run]
    let number = if is_number(who) { who } else { &[] };
    lcs::notification(notice, number, core::str::from_utf8(who).unwrap_or_default())
}

impl Vnet {
    /// Whether the phone takes a position request, as its classmark says; `None` until it gave one. A network without
    /// the services sends none.
    pub(crate) fn takes_positions(&self) -> Option<bool> {
        match self.services.as_deref() {
            Some(s) => s.positions.taken(),
            None => Some(false),
        }
    }

    /// Asks the phone, for `who` (a number or a name), where it is; `notice` is what it does with its user. False, with
    /// a line, as [`Vnet::ussd_to_ms`] is.
    pub fn position_to_ms(&mut self, fx: &mut Effects, who: &str, notice: Notice) -> bool {
        let start = match notice {
            Notice::Tell => Start::Position,
            Notice::AskElseYes => Start::PositionElseYes,
            Notice::AskElseNo => Start::PositionElseNo,
        };
        let line = format!("position request for the phone from {who}");
        self.start_to_ms(fx, start, UssdData::gsm7(who, NAME_MAX), &line)
    }

    /// The last request became `fate`.
    pub(crate) fn position_is(&mut self, fate: Fate) {
        if let Some(s) = self.services.as_deref_mut() {
            s.positions.fate = fate;
        }
    }

    /// The phone's answer to a request that came with `notice`, and the host's line for it.
    pub(crate) fn position_answered(&mut self, fx: &mut Effects, notice: Notice, c: Option<Component<'_>>) {
        let (fate, what) = match c {
            Some(Component::Result { arg, .. }) => match lcs::answer(arg) {
                Some(true) => (Fate::Allowed, String::from("allowed on the phone")),
                Some(false) => (Fate::Refused, String::from("refused on the phone")),
                None => (Fate::Shown, String::from("shown by the phone")),
            },
            Some(Component::Error { code, .. }) => {
                (Fate::NotTaken, format!("the phone does not take it (error {code})"))
            }
            Some(Component::Reject) => (Fate::NotTaken, String::from("the phone does not know it")),
            _ => (nobody(notice), String::from("ended by the phone")),
        };
        self.position_is(fate);
        vout!(self, fx, "NET  position request: {what}");
    }

    /// Nobody answered a request in time (24.030 s4.1.1: the default the request came with), and the host's line for it.
    pub(crate) fn position_unanswered(&mut self, fx: &mut Effects, notice: Notice) {
        self.position_is(nobody(notice));
        let what = match notice {
            Notice::Tell => "",
            Notice::AskElseYes => ", which allows it",
            Notice::AskElseNo => ", which refuses it",
        };
        vout!(self, fx, "NET  position request: no answer from the phone{what}");
    }
}
